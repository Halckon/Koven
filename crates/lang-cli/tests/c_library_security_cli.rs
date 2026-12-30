//! End-to-end isolation, const-project, and header-ordering tests for C ABI library builds:
//! - Workspace dependency functions cannot be directly re-exported and stay hidden in symbol tables
//! - Multi-file `--project` with `const val` across packages builds static & shared C11/C++17 libs
//! - Header preserves explicit `--export` declaration order and handles UTF-8/Unicode comments

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kovenc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
}

fn run_ok(mut cmd: Command, label: &str) -> Output {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("spawn {label}: {e}"));
    assert!(
        out.status.success(),
        "{label} failed (code={:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    out
}

fn defined_global_symbols(artifact: &Path) -> Vec<String> {
    let out = run_ok(
        {
            let mut cmd = Command::new("nm");
            cmd.args(["-gU"]).arg(artifact);
            cmd
        },
        &format!("nm -gU {}", artifact.display()),
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.ends_with(':') {
                return None;
            }
            trimmed.split_whitespace().last().map(str::to_owned)
        })
        .collect()
}

#[test]
fn cli_rejects_direct_export_of_workspace_dependency_function_and_hides_dep_symbols() {
    let temp = TempDir::create("koven-c-sec-dep-iso");
    let ws_root = temp.path().join("ws");
    fs::create_dir_all(ws_root.join("dep/src/dep")).expect("create dep dir");
    fs::create_dir_all(ws_root.join("app/src/app")).expect("create app dir");

    let ws_manifest = ws_root.join("project.toml");
    fs::write(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"dep\", \"app\"]\n",
    )
    .expect("write ws manifest");

    fs::write(
        ws_root.join("dep/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"dep\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write dep manifest");
    fs::write(
        ws_root.join("dep/src/dep/Core.ko"),
        "package dep\n\nfun secret_dep_fn(x: Int): Int {\n    return x * 17 + 3\n}\n",
    )
    .expect("write dep Core.ko");

    fs::write(
        ws_root.join("app/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"app\"\nsource-roots = [\"src\"]\n\n[dependencies]\ndep = { path = \"../dep\" }\n",
    )
    .expect("write app manifest");
    fs::write(
        ws_root.join("app/src/app/Api.ko"),
        "package app\n\nimport dep.secret_dep_fn\n\nfun public_entry(x: Int): Int {\n    return secret_dep_fn(x) + 1\n}\n",
    )
    .expect("write app Api.ko");

    // 1. Attempting to directly export a dependency's function from `--member=app` must fail.
    let bad_dist = temp.path().join("bad_dist");
    let rejected = kovenc()
        .args([
            "build",
            &format!("--workspace={}", ws_manifest.display()),
            "--member=app",
            "--lib-kind=static",
            "--lib-name=app_bad",
            "--export=dep.secret_dep_fn:leaked_dep",
            &format!("--out-dir={}", bad_dist.display()),
        ])
        .output()
        .expect("spawn kovenc dep export rejection");
    assert!(
        !rejected.status.success(),
        "exporting dependency function directly must fail"
    );
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("was not found"),
        "expected missing entry diagnostic, got:\n{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    assert!(
        !bad_dist.exists(),
        "rejected build must not create output directory"
    );

    // 2. Exporting `app.public_entry` succeeds and hides `secret_dep_fn` in both .a and .dylib/.so.
    let dist = temp.path().join("dist");
    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    &format!("--workspace={}", ws_manifest.display()),
                    "--member=app",
                    &format!("--lib-kind={kind}"),
                    "--lib-name=app_iso",
                    "--export=app.public_entry:app_entry",
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("build app_iso ({kind})"),
        );
    }

    let shared_name = if cfg!(target_os = "macos") {
        "libapp_iso.dylib"
    } else {
        "libapp_iso.so"
    };
    let expected_sym = if cfg!(target_os = "macos") {
        "_app_entry"
    } else {
        "app_entry"
    };
    for file in ["libapp_iso.a", shared_name] {
        let syms = defined_global_symbols(&dist.join(file));
        assert!(
            syms.iter().any(|s| s == expected_sym),
            "{file} missing `{expected_sym}` in {syms:?}"
        );
        assert!(
            !syms.iter().any(|s| s.contains("secret_dep_fn")),
            "{file} leaked dependency symbol in {syms:?}"
        );
    }

    let host_c = temp.path().join("host.c");
    fs::write(
        &host_c,
        "#include \"app_iso.h\"\n#include <stdio.h>\nint main(void) { int32_t v = app_entry(2); if (v != 38) return 1; printf(\"iso:%d\\n\", v); return 0; }\n",
    )
    .expect("write host.c");
    let exe = temp.path().join("iso_host");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-lapp_iso",
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile iso_host",
    );
    let run = run_ok(Command::new(&exe), "run iso_host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "iso:38");
}

#[test]
fn cli_multi_file_project_const_val_exports_work_in_static_and_shared_c11_and_cpp17() {
    let temp = TempDir::create("koven-c-sec-const-proj");
    let proj = temp.path().join("const_proj");
    fs::create_dir_all(proj.join("src/cfg")).expect("create src/cfg");
    fs::create_dir_all(proj.join("src/api")).expect("create src/api");

    let manifest = proj.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"const_proj\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    fs::write(
        proj.join("src/cfg/Constants.ko"),
        "package cfg\n\nconst val BASE_OFFSET: Long = 100000L\nconst val FACTOR: Int = 7\n",
    )
    .expect("write Constants.ko");
    fs::write(
        proj.join("src/api/Compute.ko"),
        r#"package api

import cfg.BASE_OFFSET
import cfg.FACTOR

fun scale_int(x: Int): Int {
    return x * FACTOR
}

fun offset_long(x: Long): Long {
    return x + BASE_OFFSET
}
"#,
    )
    .expect("write Compute.ko");

    let dist = temp.path().join("dist");
    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    &format!("--project={}", manifest.display()),
                    &format!("--lib-kind={kind}"),
                    "--lib-name=const_proj_lib",
                    "--export=api.scale_int:cp_scale",
                    "--export=api.offset_long:cp_offset",
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("build const_proj ({kind})"),
        );
    }

    let host_c = temp.path().join("host.c");
    fs::write(
        &host_c,
        "#include \"const_proj_lib.h\"\n#include <stdio.h>\nint main(void) { if (cp_scale(6) != 42 || cp_offset(23) != 100023) return 1; printf(\"c11_const_ok\\n\"); return 0; }\n",
    )
    .expect("write host.c");
    let exe_c = temp.path().join("host_c");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("libconst_proj_lib.a").to_str().unwrap(),
                "-o",
                exe_c.to_str().unwrap(),
            ]);
            cmd
        },
        "compile C11 const project host",
    );
    let out_c = run_ok(Command::new(&exe_c), "run C11 const project host");
    assert_eq!(
        String::from_utf8_lossy(&out_c.stdout).trim(),
        "c11_const_ok"
    );

    let host_cpp = temp.path().join("host.cpp");
    fs::write(
        &host_cpp,
        "#include \"const_proj_lib.h\"\n#include <cstdio>\nint main() { if (cp_scale(9) != 63 || cp_offset(-100000) != 0) return 1; std::printf(\"cpp17_const_ok\\n\"); return 0; }\n",
    )
    .expect("write host.cpp");
    let exe_cpp = temp.path().join("host_cpp");
    run_ok(
        {
            let mut cmd = Command::new("c++");
            cmd.args([
                "-std=c++17",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_cpp.to_str().unwrap(),
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-lconst_proj_lib",
                "-o",
                exe_cpp.to_str().unwrap(),
            ]);
            cmd
        },
        "compile C++17 const project host",
    );
    let out_cpp = run_ok(Command::new(&exe_cpp), "run C++17 const project host");
    assert_eq!(
        String::from_utf8_lossy(&out_cpp.stdout).trim(),
        "cpp17_const_ok"
    );
}

#[test]
fn cli_header_preserves_export_declaration_order_and_handles_unicode_comments() {
    let temp = TempDir::create("koven-c-sec-order");
    let src = temp.path().join("unicode_order.ko");
    fs::write(
        &src,
        r#"// 中文注释与希腊字母 αβγδ — 确认 UTF-8 注释不影响 C ABI 导出
fun z_fn(x: Int): Int { return x + 1 }
fun a_fn(x: Int): Int { return x + 2 }
fun m_fn(x: Int): Int { return x + 3 }
fun b_fn(x: Int): Int { return x + 4 }
"#,
    )
    .expect("write unicode_order.ko");

    let dist = temp.path().join("dist");
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=order_lib",
                "--export=z_fn:api_z",
                "--export=a_fn:api_a",
                "--export=m_fn:api_m",
                "--export=b_fn:api_b",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "build order_lib",
    );

    let header = fs::read_to_string(dist.join("order_lib.h")).expect("read order_lib.h");
    let pos_z = header.find("api_z(").expect("missing api_z");
    let pos_a = header.find("api_a(").expect("missing api_a");
    let pos_m = header.find("api_m(").expect("missing api_m");
    let pos_b = header.find("api_b(").expect("missing api_b");
    assert!(
        pos_z < pos_a && pos_a < pos_m && pos_m < pos_b,
        "header must preserve exact --export order (z < a < m < b):\n{header}"
    );

    let host_c = temp.path().join("order_host.c");
    fs::write(
        &host_c,
        "#include \"order_lib.h\"\n#include <stdio.h>\nint main(void) { int32_t s = api_z(10) + api_a(10) + api_m(10) + api_b(10); if (s != 50) return 1; printf(\"order_ok:%d\\n\", s); return 0; }\n",
    )
    .expect("write order_host.c");
    let exe = temp.path().join("order_host");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("liborder_lib.a").to_str().unwrap(),
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile order_host",
    );
    let run = run_ok(Command::new(&exe), "run order_host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "order_ok:50");
}

#[test]
fn cli_trailing_slash_out_dir_and_workspace_usage_hint_remain_clean() {
    let temp = TempDir::create("koven-c-sec-slash");
    let src = temp.path().join("slash.ko");
    fs::write(&src, "fun bump(x: Int): Int { return x + 9 }\n").expect("write slash.ko");

    // 1. Trailing slash on --out-dir must still produce working verbatim `link:` commands.
    for (kind, lib_name, subdir) in [
        ("static", "slash_st", "out_st"),
        ("shared", "slash_sh", "out_sh"),
    ] {
        let out_dir = temp.path().join(subdir);
        let out_with_slash = format!("{}/", out_dir.display());
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    &format!("--lib-kind={kind}"),
                    &format!("--lib-name={lib_name}"),
                    &format!("--export=bump:{lib_name}_bump"),
                    &format!("--out-dir={out_with_slash}"),
                ]);
                cmd
            },
            &format!("build with trailing slash ({kind})"),
        );
        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = stdout
            .lines()
            .find_map(|line| line.strip_prefix("link: "))
            .map(str::trim)
            .expect("missing link: line");

        let client_dir = temp.path().join(format!("client_{kind}"));
        fs::create_dir_all(&client_dir).expect("create client dir");
        fs::write(
            client_dir.join("client.c"),
            format!(
                "#include \"{lib_name}.h\"\n#include <stdio.h>\nint main(void) {{ if ({lib_name}_bump(33) != 42) return 1; printf(\"slash_ok\\n\"); return 0; }}\n"
            ),
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&client_dir).args(["-c", link_cmd]);
                cmd
            },
            &format!("verbatim link for trailing slash ({kind})"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run trailing slash client ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "slash_ok");
    }

    // 2. Workspace usage error mentions `--lib-kind` alongside `--entry`.
    let bad_ws = kovenc()
        .args(["build", "--workspace", "missing_ws.toml"])
        .output()
        .expect("spawn kovenc bad ws");
    assert_eq!(bad_ws.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&bad_ws.stderr);
    assert!(
        stderr.contains("--lib-kind"),
        "workspace usage error should mention --lib-kind:\n{stderr}"
    );
}

#[test]
fn cli_shared_library_remains_runnable_after_relocating_to_new_rpath_directory() {
    let temp = TempDir::create("koven-c-sec-reloc");
    let src = temp.path().join("reloc.ko");
    fs::write(
        &src,
        "fun mul_add(a: Int, b: Int): Int { return a * 11 + b }\n",
    )
    .expect("write reloc.ko");

    let orig_dir = temp.path().join("dist_orig");
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=shared",
                "--lib-name=reloc",
                "--export=mul_add:reloc_mul_add",
                &format!("--out-dir={}", orig_dir.display()),
            ]);
            cmd
        },
        "build reloc shared library",
    );

    let shared_name = if cfg!(target_os = "macos") {
        "libreloc.dylib"
    } else {
        "libreloc.so"
    };
    let moved_dir = temp.path().join("dist_relocated");
    fs::create_dir_all(&moved_dir).expect("create moved_dir");
    fs::rename(orig_dir.join(shared_name), moved_dir.join(shared_name))
        .expect("relocate shared library");
    fs::rename(orig_dir.join("reloc.h"), moved_dir.join("reloc.h")).expect("relocate header");
    fs::remove_dir_all(&orig_dir).expect("remove original build dir");
    assert!(
        !orig_dir.exists(),
        "original build dir must be completely removed before linking"
    );

    let host_c = temp.path().join("reloc_host.c");
    fs::write(
        &host_c,
        "#include \"reloc.h\"\n#include <stdio.h>\nint main(void) { int32_t v = reloc_mul_add(4, 5); if (v != 49) return 1; printf(\"reloc_ok:%d\\n\", v); return 0; }\n",
    )
    .expect("write reloc_host.c");
    let exe = temp.path().join("reloc_host");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                moved_dir.to_str().unwrap(),
                host_c.to_str().unwrap(),
                "-L",
                moved_dir.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", moved_dir.display()),
                "-lreloc",
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile host against relocated shared library",
    );
    let run = run_ok(Command::new(&exe), "run relocated host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "reloc_ok:49");
}

#[test]
fn cli_header_passes_ultra_strict_warning_flags_and_rejects_non_ascii_c_symbol() {
    let temp = TempDir::create("koven-c-sec-strict");
    let src = temp.path().join("strict.ko");
    fs::write(
        &src,
        r#"fun f_i8(x: Byte): Byte { return x }
fun f_u8(x: UByte): UByte { return x }
fun f_i16(x: Short): Short { return x }
fun f_u16(x: UShort): UShort { return x }
fun f_i32(x: Int): Int { return x }
fun f_u32(x: UInt): UInt { return x }
fun f_i64(x: Long): Long { return x }
fun f_u64(x: ULong): ULong { return x }
fun f_void(): Unit {}
"#,
    )
    .expect("write strict.ko");

    // 1. Reject non-ASCII UTF-8 and digit-leading C export symbols before creating out_dir.
    let bad_dist = temp.path().join("bad_non_ascii_dist");
    for bad_export in ["f_i32:计算", "f_i32:0abc"] {
        let out = kovenc()
            .args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=strict_bad",
                &format!("--export={bad_export}"),
                &format!("--out-dir={}", bad_dist.display()),
            ])
            .output()
            .expect("spawn kovenc bad export");
        assert_eq!(out.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("invalid C export identifier"),
            "export={bad_export}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(!bad_dist.exists(), "bad export must not create out_dir");

    // 2. Build valid static lib and compile C11 host with ultra-strict warning flags.
    let dist = temp.path().join("dist");
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=strict_all",
                "--export=f_i8:st_i8",
                "--export=f_u8:st_u8",
                "--export=f_i16:st_i16",
                "--export=f_u16:st_u16",
                "--export=f_i32:st_i32",
                "--export=f_u32:st_u32",
                "--export=f_i64:st_i64",
                "--export=f_u64:st_u64",
                "--export=f_void:st_void",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "build strict_all static lib",
    );

    let host_c = temp.path().join("ultra_strict.c");
    fs::write(
        &host_c,
        r#"#include "strict_all.h"
#include <stdio.h>

int main(void) {
    st_void();
    if (st_i8(-5) != -5 || st_u8(200u) != 200u) return 1;
    if (st_i16(-1000) != -1000 || st_u16(60000u) != 60000u) return 2;
    if (st_i32(-77) != -77 || st_u32(77u) != 77u) return 3;
    if (st_i64(-9999999999LL) != -9999999999LL || st_u64(9999999999ULL) != 9999999999ULL) return 4;
    printf("ultra_strict_ok\n");
    return 0;
}
"#,
    )
    .expect("write ultra_strict.c");
    let exe = temp.path().join("ultra_strict");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Wmissing-prototypes",
                "-Wconversion",
                "-Wsign-conversion",
                "-Wshadow",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("libstrict_all.a").to_str().unwrap(),
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile ultra-strict C11 host",
    );
    let run = run_ok(Command::new(&exe), "run ultra-strict C11 host");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "ultra_strict_ok"
    );
}

#[test]
fn cli_failed_missing_or_private_rebuild_preserves_existing_dist_and_leaves_no_stage_dirs() {
    let temp = TempDir::create("koven-c-sec-preserve");
    let src = temp.path().join("good.ko");
    fs::write(&src, "fun ok_fn(x: Int): Int { return x + 1 }\n").expect("write good.ko");

    let proj = temp.path().join("proj");
    fs::create_dir_all(proj.join("src/p")).expect("create src/p");
    let manifest = proj.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"p\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    fs::write(
        proj.join("src/p/Api.ko"),
        "package p\n\nprivate fun hidden_fn(x: Int): Int { return x }\nfun open_fn(x: Int): Int { return hidden_fn(x) }\n",
    )
    .expect("write Api.ko");

    let dist = temp.path().join("dist");
    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    &format!("--lib-kind={kind}"),
                    "--lib-name=keep_lib",
                    "--export=ok_fn:keep_ok",
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("initial keep_lib build ({kind})"),
        );
    }

    let header_path = dist.join("keep_lib.h");
    let static_path = dist.join("libkeep_lib.a");
    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libkeep_lib.dylib"
    } else {
        "libkeep_lib.so"
    });
    let header_before = fs::read(&header_path).expect("read header");
    let static_before = fs::read(&static_path).expect("read static");
    let shared_before = fs::read(&shared_path).expect("read shared");

    // 1. Failing single-file rebuild with missing Koven function.
    let miss = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-kind=shared",
            "--lib-name=keep_lib",
            "--export=does_not_exist:keep_missing",
            &format!("--out-dir={}", dist.display()),
        ])
        .output()
        .expect("spawn missing export rebuild");
    assert!(!miss.status.success());
    assert!(
        String::from_utf8_lossy(&miss.stderr).contains("was not found"),
        "expected missing diagnostic:\n{}",
        String::from_utf8_lossy(&miss.stderr)
    );

    // 2. Failing project rebuild requesting a private function into the same dist/.
    let priv_fail = kovenc()
        .args([
            "build",
            &format!("--project={}", manifest.display()),
            "--lib-kind=static",
            "--lib-name=keep_lib",
            "--export=p.hidden_fn:keep_hidden",
            &format!("--out-dir={}", dist.display()),
        ])
        .output()
        .expect("spawn private export rebuild");
    assert!(!priv_fail.status.success());
    assert!(
        String::from_utf8_lossy(&priv_fail.stderr).contains("private"),
        "expected private diagnostic:\n{}",
        String::from_utf8_lossy(&priv_fail.stderr)
    );

    // 3. Existing artifacts must be byte-for-byte intact and no staging dirs left behind.
    assert_eq!(fs::read(&header_path).expect("h"), header_before);
    assert_eq!(fs::read(&static_path).expect("a"), static_before);
    assert_eq!(fs::read(&shared_path).expect("s"), shared_before);
    let leftovers: Vec<_> = fs::read_dir(&dist)
        .expect("read dist")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "unexpected leftover stage dirs: {leftovers:?}"
    );
}

#[test]
fn cli_routes_library_flags_without_lib_kind_to_missing_lib_kind_and_rejects_empty_path_flags() {
    let temp = TempDir::create("koven-c-sec-routing");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x + 1 }\n").expect("write entry.ko");
    let dist = temp.path().join("dist");

    // 1. Omitting `--lib-kind` while passing `--lib-name`/`--export`/`--out-dir` routes to library build.
    let no_kind = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            dist.to_str().unwrap(),
        ])
        .output()
        .expect("spawn kovenc without --lib-kind");
    assert_eq!(no_kind.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&no_kind.stderr).contains("missing --lib-kind"),
        "expected missing --lib-kind diagnostic, got:\n{}",
        String::from_utf8_lossy(&no_kind.stderr)
    );
    assert!(!dist.exists(), "failed build must not create out_dir");

    // 2. Empty space-separated `--out-dir ""` and `--project ""` are rejected early.
    for args in [
        vec![
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            "",
        ],
        vec![
            "build",
            "--project",
            "",
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            dist.to_str().unwrap(),
        ],
    ] {
        let out = kovenc()
            .args(&args)
            .output()
            .expect("spawn kovenc empty path flag");
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("missing value for"),
            "args={args:?}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !dist.exists(),
        "empty flag rejection must not create out_dir"
    );
}

#[test]
fn cli_single_file_with_source_root_exports_package_qualified_fn_and_hides_helpers() {
    let temp = TempDir::create("koven-c-sec-srcroot");
    let root = temp.path().join("src");
    fs::create_dir_all(root.join("api")).expect("create src/api");

    let entry = root.join("api/Entry.ko");
    fs::write(
        &entry,
        r#"package api

private fun secret_mul(x: Int): Int { return x * 13 + 2 }
fun unexported_bias(x: Int): Int { return x + 1 }
fun api_calc(x: Int): Int { return unexported_bias(secret_mul(x)) }
"#,
    )
    .expect("write api/Entry.ko");

    let dist = temp.path().join("dist");
    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    entry.to_str().unwrap(),
                    "--source-root",
                    root.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name",
                    "sr_lib",
                    "--export",
                    "api_calc:sr_calc",
                    "--out-dir",
                    dist.to_str().unwrap(),
                ]);
                cmd
            },
            &format!("build single-file with --source-root ({kind})"),
        );
    }

    let shared_name = if cfg!(target_os = "macos") {
        "libsr_lib.dylib"
    } else {
        "libsr_lib.so"
    };
    let expected_sym = if cfg!(target_os = "macos") {
        "_sr_calc"
    } else {
        "sr_calc"
    };
    for file in ["libsr_lib.a", shared_name] {
        let syms = defined_global_symbols(&dist.join(file));
        assert!(
            syms.iter().any(|s| s == expected_sym),
            "{file} missing `{expected_sym}` in {syms:?}"
        );
        assert!(
            !syms
                .iter()
                .any(|s| s.contains("secret_mul") || s.contains("unexported_bias")),
            "{file} leaked internal helper symbol in {syms:?}"
        );
    }

    let host_c = temp.path().join("sr_host.c");
    fs::write(
        &host_c,
        "#include \"sr_lib.h\"\n#include <stdio.h>\nint main(void) { int32_t v = sr_calc(3); if (v != 42) return 1; printf(\"sr_ok:%d\\n\", v); return 0; }\n",
    )
    .expect("write sr_host.c");
    let exe = temp.path().join("sr_host");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("libsr_lib.a").to_str().unwrap(),
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile sr_host",
    );
    let run = run_ok(Command::new(&exe), "run sr_host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "sr_ok:42");
}
