//! Extended CLI compatibility tests for C++17 headers, const-unit libraries,
//! `--message-format=json`, same-name `--export`, and v0.1 hard-rejection rules.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "koven-c-lib-compat-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

const CONST_LIB_SOURCE: &str = r#"
const val BASE_OFFSET = 100
const val SCALE = 3

fun addWithOffset(a: Int, b: Int): Int = a * SCALE + b + BASE_OFFSET

fun noopUnit(x: Int): Unit {
    val _tmp = x + BASE_OFFSET
}
"#;

const CPP17_HOST_CLIENT: &str = r#"
#include "const_koven.h"
#include <cstdint>
#include <iostream>

int main() {
    const int32_t value = addWithOffset(7, 5); // 7 * 3 + 5 + 100 = 126
    if (value != 126) {
        std::cerr << "FAIL cpp17 addWithOffset: got=" << value << "\n";
        return 1;
    }
    noopUnit(value);
    std::cout << "cpp17_host ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_const_unit_library_and_links_with_cpp17_host() {
    let dir = TempDir::create("cpp17-const");
    let source = dir.path().join("const_lib.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CONST_LIB_SOURCE).expect("write const_lib.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    // Exercise same-name `--export <fn>` shorthand, default header name `<lib_name>.h`,
    // `-o <dir>` alias for `--out-dir`, and const-unit lowering (`emit_native_const_c_library_object`).
    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "const_koven",
            "--export",
            "addWithOffset",
            "--export",
            "noopUnit",
            "-o",
            dist_str,
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} const-unit build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("const_koven.h")).expect("read const_koven.h");
    assert!(header.contains("extern \"C\""), "missing C++ extern guard");
    assert!(
        header.contains("KOVEN_API int32_t addWithOffset(int32_t arg0, int32_t arg1);"),
        "missing addWithOffset prototype:\n{header}"
    );
    assert!(
        header.contains("KOVEN_API void noopUnit(int32_t arg0);"),
        "missing noopUnit prototype:\n{header}"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST_CLIENT).expect("write host.cpp");

    let static_exe = dir.path().join("cpp_static");
    let cxx_static = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg(dist.join("libconst_koven.a"))
        .arg("-o")
        .arg(&static_exe)
        .output()
        .expect("compile C++17 host against static lib");
    assert!(
        cxx_static.status.success(),
        "C++17 static link failed:\n{}",
        String::from_utf8_lossy(&cxx_static.stderr)
    );
    let run_static = Command::new(&static_exe)
        .output()
        .expect("run C++17 static host");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "cpp17_host ok"
    );

    let shared_exe = dir.path().join("cpp_shared");
    let cxx_shared = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lconst_koven")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&shared_exe)
        .output()
        .expect("compile C++17 host against shared lib");
    assert!(
        cxx_shared.status.success(),
        "C++17 shared link failed:\n{}",
        String::from_utf8_lossy(&cxx_shared.stderr)
    );
    let run_shared = Command::new(&shared_exe)
        .output()
        .expect("run C++17 shared host");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "cpp17_host ok"
    );
}

const REJECTION_SOURCE: &str = r#"
fun okA(x: Int): Int = x + 1
fun okB(x: Int): Int = x + 2
fun badInoutStr(inout s: String): Unit { s = "hi" }
"#;

#[test]
fn cli_enforces_v01_hard_rejections_and_json_frontend_diagnostics() {
    let dir = TempDir::create("rejections");
    let source = dir.path().join("reject.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, REJECTION_SOURCE).expect("write reject.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let cases: &[(&str, &[&str])] = &[
        (
            "non-scalar inout parameter",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "badInoutStr:rej_bad_inout",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "duplicate export symbol",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:dup_sym",
                "--export",
                "okB:dup_sym",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "koven runtime prefix",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:koven_init",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "double-underscore koven runtime prefix",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:__koven_internal",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "reserved libc symbol",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:malloc",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "C11 keyword export",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:return",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "invalid C11 identifier",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--export",
                "okA:123bad",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "path traversal in --lib-name",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "../evil",
                "--export",
                "okA:ok_a",
                "--out-dir",
                dist_str,
            ],
        ),
        (
            "path traversal in --header-name",
            &[
                "build",
                source_str,
                "--lib-kind",
                "static",
                "--lib-name",
                "rej",
                "--header-name",
                "../evil.h",
                "--export",
                "okA:ok_a",
                "--out-dir",
                dist_str,
            ],
        ),
    ];

    for (label, args) in cases {
        let out = run_kovenc(args);
        assert_ne!(
            out.status.code(),
            Some(0),
            "expected failure for {label}, but succeeded"
        );
    }

    // Frontend type error with `--message-format=json` exits 1 and emits JSON on stderr.
    let bad_src = dir.path().join("bad_type.ko");
    fs::write(&bad_src, "fun broken(x: Int): Int = \"not_an_int\"\n").expect("write bad_type.ko");
    let json_out = run_kovenc(&[
        "--message-format=json",
        "build",
        bad_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "rej",
        "--export",
        "broken:rej_broken",
        "--out-dir",
        dist_str,
    ]);
    assert_eq!(json_out.status.code(), Some(1), "{json_out:?}");
    let stderr = String::from_utf8_lossy(&json_out.stderr);
    assert!(
        stderr.trim_start().starts_with('{') && stderr.contains("\"severity\""),
        "expected JSON diagnostic on stderr, got:\n{stderr}"
    );
}

#[test]
fn cli_sanitizes_hyphenated_library_name_in_header_guard_for_c11_and_cpp17() {
    let dir = TempDir::create("hyphen-guard");
    let source = dir.path().join("hyphen.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, "fun doubleIt(x: Int): Int = x * 2\n").expect("write hyphen.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let built = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "my-math",
            "--export",
            "doubleIt:my_math_double",
            "--out-dir",
            dist_str,
        ]);
        assert_eq!(
            built.status.code(),
            Some(0),
            "hyphenated {kind} build failed:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("my-math.h")).expect("read my-math.h");
    assert!(
        header.contains("#ifndef KOVEN_MY_MATH_") && header.contains("#define KOVEN_MY_MATH_"),
        "expected sanitized include guard KOVEN_MY_MATH_<HASH>_H:\n{header}"
    );

    // Include twice to verify header guard idempotence under strict C11 & C++17.
    let client_c = dir.path().join("client.c");
    fs::write(
        &client_c,
        r#"#include "my-math.h"
#include "my-math.h"
#include <stdio.h>
int main(void) {
    int32_t v = my_math_double(21);
    if (v != 42) return 1;
    printf("c11:%d\n", v);
    return 0;
}
"#,
    )
    .expect("write client.c");

    let exe_c = dir.path().join("client_c");
    let cc = Command::new("cc")
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&client_c)
        .arg(dist.join("libmy-math.a"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile hyphenated C11 client");
    assert!(
        cc.status.success(),
        "C11 hyphenated compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 client");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run_c.stdout).trim(), "c11:42");

    let client_cpp = dir.path().join("client.cpp");
    fs::write(
        &client_cpp,
        r#"#include "my-math.h"
#include "my-math.h"
#include <iostream>
int main() {
    int32_t v = my_math_double(21);
    if (v != 42) return 1;
    std::cout << "cpp17:" << v << "\n";
    return 0;
}
"#,
    )
    .expect("write client.cpp");

    let exe_cpp = dir.path().join("client_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&client_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lmy-math")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile hyphenated C++17 client");
    assert!(
        cxx.status.success(),
        "C++17 hyphenated compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 client");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run_cpp.stdout).trim(), "cpp17:42");
}

#[test]
fn cli_rejects_file_out_dir_early_and_protects_project_manifest_from_header_overlap() {
    let dir = TempDir::create("path-safety");
    let source = dir.path().join("ok.ko");
    fs::write(&source, "fun id(x: Int): Int = x\n").expect("write ok.ko");

    let blocking_file = dir.path().join("not_a_dir");
    fs::write(&blocking_file, "occupied").expect("write blocking file");

    let file_out_err = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "demo",
        "--export",
        "id:demo_id",
        "--out-dir",
        blocking_file.to_str().unwrap(),
    ]);
    assert_eq!(file_out_err.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&file_out_err.stderr).contains("points to an existing file"),
        "stderr:\n{}",
        String::from_utf8_lossy(&file_out_err.stderr)
    );
    assert_eq!(
        fs::read_to_string(&blocking_file).expect("read blocking file"),
        "occupied"
    );

    // Project mode must reject `--header-name project.toml` when `--out-dir` is the project dir.
    let proj_dir = dir.path().join("proj");
    fs::create_dir_all(proj_dir.join("src")).expect("create proj/src");
    let manifest = proj_dir.join("project.toml");
    let manifest_body = "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"guard\"\nsource-roots = [\"src\"]\n";
    fs::write(&manifest, manifest_body).expect("write project.toml");
    fs::write(
        proj_dir.join("src/Lib.ko"),
        "package guard\n\nfun id(x: Int): Int = x\n",
    )
    .expect("write Lib.ko");

    let overlap = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "guard",
        "--header-name",
        "project.toml",
        "--export",
        "guard.id:guard_id",
        "--out-dir",
        proj_dir.to_str().unwrap(),
    ]);
    assert_ne!(overlap.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&overlap.stderr).contains("overlaps manifest or source"),
        "stderr:\n{}",
        String::from_utf8_lossy(&overlap.stderr)
    );
    assert_eq!(
        fs::read_to_string(&manifest).expect("manifest preserved"),
        manifest_body
    );
}
