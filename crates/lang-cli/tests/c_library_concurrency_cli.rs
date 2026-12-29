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

    for (export_arg, expected) in [
        ("f:class", "invalid C export identifier"),
        ("f:namespace", "invalid C export identifier"),
        ("f:nullptr", "invalid C export identifier"),
        ("f:KOVEN_API", "conflicts with Koven runtime"),
        ("f:int32_t", "conflicts with Koven runtime"),
        (
            "f:KOVEN_MY_MATH_H",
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
