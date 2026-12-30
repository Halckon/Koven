//! End-to-end concurrency, dual-artifact, and workspace CLI resilience tests for C ABI libraries:
//! - Empty space-separated `--workspace ""` and `--member ""` fail fast at CLI usage level
//! - Concurrent parallel `kovenc build` invocations into a shared `--out-dir` avoid staging collisions
//! - Static + shared artifacts for the same `--lib-name` coexist in one `--out-dir` for C11 and C++17

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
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

#[test]
fn cli_rejects_empty_space_separated_workspace_and_member_flags_cleanly() {
    let temp = TempDir::create("koven-c-conc-ws-empty");
    let manifest = temp.path().join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"p\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    let dist = temp.path().join("dist");

    for args in [
        vec![
            "build".to_owned(),
            "--workspace".to_owned(),
            String::new(),
            "--member".to_owned(),
            "app".to_owned(),
            "--lib-kind".to_owned(),
            "static".to_owned(),
            "--lib-name".to_owned(),
            "demo".to_owned(),
            "--export".to_owned(),
            "app.f:demo_f".to_owned(),
            "--out-dir".to_owned(),
            dist.display().to_string(),
        ],
        vec![
            "build".to_owned(),
            "--workspace".to_owned(),
            manifest.display().to_string(),
            "--member".to_owned(),
            String::new(),
            "--lib-kind".to_owned(),
            "static".to_owned(),
            "--lib-name".to_owned(),
            "demo".to_owned(),
            "--export".to_owned(),
            "app.f:demo_f".to_owned(),
            "--out-dir".to_owned(),
            dist.display().to_string(),
        ],
    ] {
        let out = kovenc()
            .args(&args)
            .output()
            .expect("spawn kovenc empty space-separated workspace/member");
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--lib-kind"),
            "args={args:?}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !dist.exists(),
        "invalid workspace invocations must not create dist"
    );
}

#[test]
fn cli_supports_concurrent_parallel_builds_into_shared_out_dir_without_stage_collisions() {
    let temp = TempDir::create("koven-c-conc-parallel");
    let src_a = temp.path().join("a.ko");
    let src_b = temp.path().join("b.ko");
    fs::write(&src_a, "fun fa(x: Int): Int { return x + 10 }\n").expect("write a.ko");
    fs::write(&src_b, "fun fb(x: Int): Int { return x * 4 }\n").expect("write b.ko");
    let dist = temp.path().join("shared_dist");
    fs::create_dir_all(&dist).expect("create shared_dist");

    let child_a = kovenc()
        .args([
            "build",
            src_a.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=par_a",
            "--export=fa:par_a_fn",
            &format!("--out-dir={}", dist.display()),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn par_a build");
    let child_b = kovenc()
        .args([
            "build",
            src_b.to_str().unwrap(),
            "--lib-kind=shared",
            "--lib-name=par_b",
            "--export=fb:par_b_fn",
            &format!("--out-dir={}", dist.display()),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn par_b build");

    let out_a = child_a.wait_with_output().expect("wait par_a");
    let out_b = child_b.wait_with_output().expect("wait par_b");
    assert!(
        out_a.status.success(),
        "par_a failed: {}",
        String::from_utf8_lossy(&out_a.stderr)
    );
    assert!(
        out_b.status.success(),
        "par_b failed: {}",
        String::from_utf8_lossy(&out_b.stderr)
    );

    let leftovers: Vec<_> = fs::read_dir(&dist)
        .expect("read shared_dist")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover stage dirs: {leftovers:?}");

    let host_c = temp.path().join("host.c");
    fs::write(
        &host_c,
        "#include \"par_a.h\"\n#include \"par_b.h\"\n#include <stdio.h>\nint main(void) { int32_t v = par_a_fn(3) + par_b_fn(5); if (v != 33) return 1; printf(\"par_ok:%d\\n\", v); return 0; }\n",
    )
    .expect("write host.c");
    let exe = temp.path().join("host");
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
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("libpar_a.a").to_str().unwrap(),
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-lpar_b",
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "co-link concurrent static + shared libraries",
    );
    let run = run_ok(Command::new(&exe), "run concurrent host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "par_ok:33");
}

#[test]
fn cli_builds_static_and_shared_for_same_lib_name_into_shared_out_dir_for_c11_and_cpp17() {
    let temp = TempDir::create("koven-c-conc-dual-pkg");
    let src = temp.path().join("dual.ko");
    fs::write(&src, "fun mix(a: Int, b: Int): Int { return a * 10 + b }\n").expect("write dual.ko");
    let dist = temp.path().join("dist");

    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name=dual_pkg",
                    "--export=mix:dual_mix",
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("build dual_pkg ({kind})"),
        );
    }

    let c_host = temp.path().join("c_host.c");
    let c_exe = temp.path().join("c_host");
    fs::write(
        &c_host,
        "#include \"dual_pkg.h\"\n#include <stdio.h>\nint main(void) { int32_t v = dual_mix(4, 2); if (v != 42) return 1; printf(\"c_static:%d\\n\", v); return 0; }\n",
    )
    .expect("write c_host.c");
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
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                c_host.to_str().unwrap(),
                dist.join("libdual_pkg.a").to_str().unwrap(),
                "-o",
                c_exe.to_str().unwrap(),
            ]);
            cmd
        },
        "link C11 static host",
    );
    let c_run = run_ok(Command::new(&c_exe), "run C11 static host");
    assert_eq!(String::from_utf8_lossy(&c_run.stdout).trim(), "c_static:42");

    let cpp_host = temp.path().join("cpp_host.cpp");
    let cpp_exe = temp.path().join("cpp_host");
    fs::write(
        &cpp_host,
        "#include \"dual_pkg.h\"\n#include <cstdio>\nint main() { int32_t v = dual_mix(7, 3); if (v != 73) return 1; std::printf(\"cpp_shared:%d\\n\", v); return 0; }\n",
    )
    .expect("write cpp_host.cpp");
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
                cpp_host.to_str().unwrap(),
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-ldual_pkg",
                "-o",
                cpp_exe.to_str().unwrap(),
            ]);
            cmd
        },
        "link C++17 shared host",
    );
    let cpp_run = run_ok(Command::new(&cpp_exe), "run C++17 shared host");
    assert_eq!(
        String::from_utf8_lossy(&cpp_run.stdout).trim(),
        "cpp_shared:73"
    );
}

#[test]
fn cli_rejects_cpp17_keywords_stdint_typedefs_and_header_guard_macro_collisions_early() {
    let temp = TempDir::create("koven-c-conc-sym-guards");
    let src = temp.path().join("ok.ko");
    fs::write(&src, "fun f(x: Int): Int { return x + 1 }\n").expect("write ok.ko");
    let dist = temp.path().join("untouched_dist");

    let my_math_guard = lang_codegen::c_abi::sanitize_library_header_guard("my-math");
    let guard_export = format!("f:{my_math_guard}");
    for (export_arg, expected) in [
        ("f:class", "invalid C export identifier"),
        ("f:namespace", "invalid C export identifier"),
        ("f:nullptr", "invalid C export identifier"),
        ("f:KOVEN_API", "conflicts with Koven runtime"),
        ("f:int32_t", "conflicts with Koven runtime"),
        ("f:intmax_t", "conflicts with Koven runtime"),
        ("f:INT32_MAX", "conflicts with Koven runtime"),
        (
            guard_export.as_str(),
            "collides with generated header guard macro",
        ),
    ] {
        let out = kovenc()
            .args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=my-math",
                "--export",
                export_arg,
                &format!("--out-dir={}", dist.display()),
            ])
            .output()
            .expect("spawn kovenc reserved/header-guard collision");
        assert_eq!(out.status.code(), Some(2), "export={export_arg}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected),
            "export={export_arg}, expected `{expected}`, got:\n{stderr}"
        );
    }
    assert!(
        !dist.exists(),
        "early C/C++ symbol rejections must not create output directory"
    );
}

#[test]
fn cli_mixed_c11_and_cpp17_multi_tu_host_shares_generated_header_without_odr_conflicts() {
    let temp = TempDir::create("koven-c-conc-multi-tu");
    let src = temp.path().join("kernel.ko");
    fs::write(
        &src,
        r#"fun scale_i32(x: Int, factor: Int): Int { return x * factor }
fun add_u64(a: ULong, b: ULong): ULong { return a + b }
"#,
    )
    .expect("write kernel.ko");
    let dist = temp.path().join("dist");

    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name=multi_tu",
                    "--export=scale_i32:mtu_scale",
                    "--export=add_u64:mtu_add_u64",
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("build multi_tu ({kind})"),
        );
    }

    let c_tu = temp.path().join("c_tu.c");
    let c_obj = temp.path().join("c_tu.o");
    fs::write(
        &c_tu,
        r#"#include "multi_tu.h"
int32_t from_c_tu(int32_t v);
int32_t from_c_tu(int32_t v) {
    return mtu_scale(v, 3);
}
"#,
    )
    .expect("write c_tu.c");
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
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                "-c",
                c_tu.to_str().unwrap(),
                "-o",
                c_obj.to_str().unwrap(),
            ]);
            cmd
        },
        "compile strict C11 TU",
    );

    let cpp_tu = temp.path().join("cpp_tu.cpp");
    let cpp_obj = temp.path().join("cpp_tu.o");
    fs::write(
        &cpp_tu,
        r#"#include "multi_tu.h"
#include <cstdio>

extern "C" int32_t from_c_tu(int32_t v);

int main() {
    int32_t c_val = from_c_tu(11);
    uint64_t cpp_val = mtu_add_u64(static_cast<uint64_t>(c_val), UINT64_C(9));
    if (c_val != 33 || cpp_val != UINT64_C(42)) return 1;
    std::printf("multi_tu_ok:%d:%llu\n", c_val, static_cast<unsigned long long>(cpp_val));
    return 0;
}
"#,
    )
    .expect("write cpp_tu.cpp");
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
                "-c",
                cpp_tu.to_str().unwrap(),
                "-o",
                cpp_obj.to_str().unwrap(),
            ]);
            cmd
        },
        "compile strict C++17 TU",
    );

    // Link C11 TU + C++17 TU against static archive
    let exe_static = temp.path().join("mixed_tu_static");
    run_ok(
        {
            let mut cmd = Command::new("c++");
            cmd.args([
                cpp_obj.to_str().unwrap(),
                c_obj.to_str().unwrap(),
                dist.join("libmulti_tu.a").to_str().unwrap(),
                "-o",
                exe_static.to_str().unwrap(),
            ]);
            cmd
        },
        "link C11+C++17 TUs with static library",
    );
    let out_s = run_ok(Command::new(&exe_static), "run static multi-TU binary");
    assert_eq!(
        String::from_utf8_lossy(&out_s.stdout).trim(),
        "multi_tu_ok:33:42"
    );

    // Link C11 TU + C++17 TU against shared library
    let exe_shared = temp.path().join("mixed_tu_shared");
    run_ok(
        {
            let mut cmd = Command::new("c++");
            cmd.args([
                cpp_obj.to_str().unwrap(),
                c_obj.to_str().unwrap(),
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-lmulti_tu",
                "-o",
                exe_shared.to_str().unwrap(),
            ]);
            cmd
        },
        "link C11+C++17 TUs with shared library",
    );
    let out_d = run_ok(Command::new(&exe_shared), "run shared multi-TU binary");
    assert_eq!(
        String::from_utf8_lossy(&out_d.stdout).trim(),
        "multi_tu_ok:33:42"
    );
}

#[test]
fn cli_handles_apostrophe_and_leading_dash_out_dir_with_verbatim_link_execution() {
    let temp = TempDir::create("koven-c-conc-special-out");
    let src = temp.path().join("calc.ko");
    fs::write(&src, "fun bump(x: Int): Int { return x + 7 }\n").expect("write calc.ko");

    let apostrophe_dir = temp.path().join("it's dist");
    let cases = [
        (
            "static",
            "apos_st",
            apostrophe_dir.display().to_string(),
            temp.path().to_path_buf(),
        ),
        (
            "shared",
            "apos_sh",
            apostrophe_dir.display().to_string(),
            temp.path().to_path_buf(),
        ),
        (
            "static",
            "dash_st",
            "-dash_dist".to_owned(),
            temp.path().to_path_buf(),
        ),
        (
            "shared",
            "dash_sh",
            "-dash_dist".to_owned(),
            temp.path().to_path_buf(),
        ),
    ];

    for (kind, lib_name, out_dir_arg, work_dir) in cases {
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.current_dir(&work_dir).args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name",
                    lib_name,
                    &format!("--export=bump:{lib_name}_bump"),
                    &format!("--out-dir={out_dir_arg}"),
                ]);
                cmd
            },
            &format!("build {lib_name} ({kind}) into {out_dir_arg}"),
        );
        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = stdout
            .lines()
            .find_map(|line| line.strip_prefix("link: "))
            .map(str::trim)
            .unwrap_or_else(|| panic!("missing link: in stdout:\n{stdout}"));

        fs::write(
            work_dir.join("client.c"),
            format!(
                "#include \"{lib_name}.h\"\n#include <stdio.h>\nint main(void) {{ int32_t v = {lib_name}_bump(35); if (v != 42) return 1; printf(\"ok:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&work_dir).args(["-c", link_cmd]);
                cmd
            },
            &format!("verbatim link command for {lib_name} ({kind}): {link_cmd}"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(work_dir.join("client"));
                cmd.current_dir(&work_dir);
                cmd
            },
            &format!("run client for {lib_name} ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "ok:42");
    }
}

#[test]
fn cli_rejects_file_ancestor_out_dir_early_before_compilation() {
    let temp = TempDir::create("koven-c-conc-file-ancestor");
    let broken_src = temp.path().join("broken.ko");
    fs::write(&broken_src, "fun broken( { invalid syntax\n").expect("write broken.ko");
    let blocker = temp.path().join("not_a_dir");
    let sentinel = b"keep-me-intact";
    fs::write(&blocker, sentinel).expect("write blocker file");
    let bad_out = blocker.join("nested").join("dist");

    let out = kovenc()
        .args([
            "build",
            broken_src.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=demo",
            "--export=broken:demo_broken",
            &format!("--out-dir={}", bad_out.display()),
        ])
        .output()
        .expect("spawn kovenc file-ancestor out-dir");
    assert_eq!(
        out.status.code(),
        Some(2),
        "file ancestor --out-dir must fail fast with exit 2 before compilation, stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("has non-directory ancestor"),
        "unexpected stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(&blocker).expect("read blocker"), sentinel);
}

#[test]
fn cli_builds_into_current_working_directory_dot_and_verifies_static_and_shared_symbols() {
    let temp = TempDir::create("koven-c-conc-dot-out");
    let src = temp.path().join("dot_src.ko");
    fs::write(
        &src,
        "fun hidden_mul(x: Int): Int { return x * 6 }\nfun pub_eval(x: Int): Int { return hidden_mul(x) + 1 }\n",
    )
    .expect("write dot_src.ko");

    let work_dir = temp.path().join("work");
    fs::create_dir_all(&work_dir).expect("create work dir");

    for kind in ["static", "shared"] {
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.current_dir(&work_dir).args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name=dot_lib",
                    "--export=pub_eval:dot_eval",
                    "--out-dir=.",
                ]);
                cmd
            },
            &format!("build dot_lib ({kind}) into --out-dir=."),
        );
        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = stdout
            .lines()
            .find_map(|line| line.strip_prefix("link: "))
            .map(str::trim)
            .unwrap_or_else(|| panic!("missing link: in stdout:\n{stdout}"));

        fs::write(
            work_dir.join("client.c"),
            "#include \"dot_lib.h\"\n#include <stdio.h>\nint main(void) { int32_t v = dot_eval(7); if (v != 43) return 1; printf(\"dot_ok:%d\\n\", v); return 0; }\n",
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&work_dir).args(["-c", link_cmd]);
                cmd
            },
            &format!("verbatim link command in cwd ({kind}): {link_cmd}"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(work_dir.join("client"));
                cmd.current_dir(&work_dir);
                cmd
            },
            &format!("run client in cwd ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "dot_ok:43");
    }

    let leftovers: Vec<_> = fs::read_dir(&work_dir)
        .expect("read work_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover stage dirs: {leftovers:?}");

    let shared_name = if cfg!(target_os = "macos") {
        "libdot_lib.dylib"
    } else {
        "libdot_lib.so"
    };
    let expected_sym = if cfg!(target_os = "macos") {
        "_dot_eval"
    } else {
        "dot_eval"
    };
    for artifact in ["libdot_lib.a", shared_name] {
        let nm = run_ok(
            {
                let mut cmd = Command::new("nm");
                cmd.args(["-gU"]).arg(work_dir.join(artifact));
                cmd
            },
            &format!("nm -gU {artifact}"),
        );
        let syms: Vec<String> = String::from_utf8_lossy(&nm.stdout)
            .lines()
            .filter_map(|line| {
                let t = line.trim();
                if t.is_empty() || t.ends_with(':') {
                    None
                } else {
                    t.split_whitespace().last().map(str::to_owned)
                }
            })
            // ELF version scripts emit the version tag symbol itself (`A KOVEN_ABI_0_1`).
            .filter(|sym| {
                !(artifact == shared_name && !cfg!(target_os = "macos") && sym == "KOVEN_ABI_0_1")
            })
            .collect();
        assert_eq!(
            syms,
            vec![expected_sym.to_owned()],
            "unexpected exported global symbols in {artifact}: {syms:?}"
        );
    }
}
