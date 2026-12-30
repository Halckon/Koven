//! End-to-end CLI tests for ADR-0052 v0.2 Step 4:
//! - Declarative `[c-library]` configuration in `project.toml` (`--c-library` + CLI overrides)
//! - Workspace member declarative `[c-library]` builds and pure-workspace rejection
//! - `--emit-pkg-config` / `pkg-config = true` `.pc` emission and guardrail validation

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "koven-c-lib-v02-cfg-{tag}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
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

fn kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("run kovenc")
}

fn compile_and_run_c(cc_args: &[&str], exe: &Path) {
    let compile = Command::new("cc")
        .args(cc_args)
        .output()
        .expect("invoke C compiler");
    assert!(
        compile.status.success(),
        "C compile failed:\nargs: {cc_args:?}\nstderr:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(exe).output().expect("run C host");
    assert!(
        run.status.success(),
        "C host failed (exit={:?}):\nstdout:\n{}\nstderr:\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn project_manifest_c_library_builds_with_flag_and_supports_cli_overrides() {
    let tmp = TempDir::create("manifest-build");
    let proj_dir = tmp.path().join("demo_proj");
    let src_dir = proj_dir.join("src/api");
    fs::create_dir_all(&src_dir).expect("create src dir");

    let manifest = proj_dir.join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "demo_proj"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "cfg_demo"
header-name = "cfg_api.h"
out-dir = "dist"
pkg-config = true
exports = [
    "api.add:cfg_add",
    "api.greet:cfg_greet",
]
"#,
    )
    .expect("write project.toml");

    fs::write(
        src_dir.join("math.ko"),
        r#"package api

fun add(a: Int, b: Int): Int = a + b

fun greet(name: String): String = "hi," + name
"#,
    )
    .expect("write koven source");

    // 1. Build using ONLY `--project <project.toml> --c-library`.
    let out = kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
    ]);
    assert!(
        out.status.success(),
        "declarative build failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let dist_dir = proj_dir.join("dist");
    let archive = dist_dir.join("libcfg_demo.a");
    let header = dist_dir.join("cfg_api.h");
    let pc_file = dist_dir.join("cfg_demo.pc");
    assert!(
        archive.is_file(),
        "expected archive at {}",
        archive.display()
    );
    assert!(header.is_file(), "expected header at {}", header.display());
    assert!(pc_file.is_file(), "expected .pc at {}", pc_file.display());
    assert!(stdout.contains("artifact:"), "{stdout}");
    assert!(stdout.contains("header:"), "{stdout}");
    assert!(stdout.contains("pkg_config:"), "{stdout}");
    assert!(stdout.contains("link:"), "{stdout}");

    // Header preserves exact manifest declaration order (`cfg_add` before `cfg_greet`).
    let header_text = fs::read_to_string(&header).expect("read header");
    let pos_add = header_text.find("cfg_add").expect("cfg_add in header");
    let pos_greet = header_text.find("cfg_greet").expect("cfg_greet in header");
    assert!(
        pos_add < pos_greet,
        "header must preserve export order:\n{header_text}"
    );

    let pc_text = fs::read_to_string(&pc_file).expect("read .pc");
    assert!(pc_text.contains("Name: cfg_demo\n"), "{pc_text}");
    assert!(pc_text.contains("Version: 0.2.0\n"), "{pc_text}");
    assert!(
        pc_text.contains("Libs: ${libdir}/libcfg_demo.a\n"),
        "{pc_text}"
    );
    assert!(pc_text.contains("Cflags: -I${includedir}\n"), "{pc_text}");

    // Compile and run a C11 host against the declarative static library.
    let host_c = tmp.path().join("host_static.c");
    fs::write(
        &host_c,
        r#"#include <assert.h>
#include <stdint.h>
#include <string.h>
#include "cfg_api.h"

int main(void) {
    assert(cfg_add(19, 23) == 42);
    const char *who = "koven";
    uint8_t buf[32];
    size_t len = 0;
    int32_t rc = cfg_greet((const uint8_t *)who, strlen(who), buf, sizeof(buf), &len);
    assert(rc == 0);
    assert(len == 8);
    assert(memcmp(buf, "hi,koven", 8) == 0);
    return 0;
}
"#,
    )
    .expect("write host_static.c");

    let host_exe = tmp.path().join("host_static");
    compile_and_run_c(
        &[
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            &format!("-I{}", dist_dir.display()),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            host_exe.to_str().unwrap(),
        ],
        &host_exe,
    );

    // If `pkg-config` is installed on the host, verify it parses our `.pc` cleanly.
    if let Ok(pc_out) = Command::new("pkg-config")
        .env("PKG_CONFIG_PATH", &dist_dir)
        .args(["--cflags", "--libs", "cfg_demo"])
        .output()
    {
        assert!(
            pc_out.status.success(),
            "pkg-config failed:\n{}",
            String::from_utf8_lossy(&pc_out.stderr)
        );
        let flags = String::from_utf8_lossy(&pc_out.stdout);
        assert!(flags.contains("-I"), "{flags}");
        assert!(flags.contains("libcfg_demo.a"), "{flags}");
    }

    // 2. CLI overrides: switch to shared library, rename, and redirect `--out-dir`
    //    while inheriting `header-name`, `exports`, and `pkg-config = true` from manifest.
    let override_dir = tmp.path().join("override_dist");
    let out_override = kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
        "--lib-kind",
        "shared",
        "--lib-name",
        "cfg_override",
        "--out-dir",
        override_dir.to_str().unwrap(),
    ]);
    assert!(
        out_override.status.success(),
        "override build failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out_override.stderr)
    );
    let shared_ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let shared_lib = override_dir.join(format!("libcfg_override.{shared_ext}"));
    let override_header = override_dir.join("cfg_api.h");
    let override_pc = override_dir.join("cfg_override.pc");
    assert!(shared_lib.is_file(), "expected {}", shared_lib.display());
    assert!(
        override_header.is_file(),
        "expected {}",
        override_header.display()
    );
    assert!(override_pc.is_file(), "expected {}", override_pc.display());

    let override_pc_text = fs::read_to_string(&override_pc).expect("read override pc");
    assert!(
        override_pc_text.contains("-Wl,-rpath,${libdir} -lcfg_override\n"),
        "{override_pc_text}"
    );

    let host_shared_exe = tmp.path().join("host_shared");
    compile_and_run_c(
        &[
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            &format!("-I{}", override_dir.display()),
            host_c.to_str().unwrap(),
            &format!("-L{}", override_dir.display()),
            &format!("-Wl,-rpath,{}", override_dir.display()),
            "-lcfg_override",
            "-o",
            host_shared_exe.to_str().unwrap(),
        ],
        &host_shared_exe,
    );
}

#[test]
fn workspace_member_c_library_declarative_build_and_pure_workspace_rejection() {
    let tmp = TempDir::create("ws-declarative");
    let ws_manifest = tmp.path().join("project.toml");
    let member_dir = tmp.path().join("mathlib");
    fs::create_dir_all(member_dir.join("src/math")).expect("create member src");

    fs::write(
        &ws_manifest,
        r#"schema = "koven.project"
version = 1

[workspace]
members = ["mathlib"]
"#,
    )
    .expect("write ws manifest");

    fs::write(
        member_dir.join("project.toml"),
        r#"schema = "koven.project"
version = 1

[project]
name = "mathlib"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "ws_math"
out-dir = "out"
exports = ["math.square:ws_square"]
"#,
    )
    .expect("write member manifest");

    fs::write(
        member_dir.join("src/math/ops.ko"),
        r#"package math

fun square(x: Int): Int = x * x
"#,
    )
    .expect("write member source");

    let out = kovenc(&[
        "build",
        "--workspace",
        ws_manifest.to_str().unwrap(),
        "--member",
        "mathlib",
        "--c-library",
    ]);
    assert!(
        out.status.success(),
        "workspace member declarative build failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out_dir = member_dir.join("out");
    assert!(out_dir.join("libws_math.a").is_file());
    assert!(out_dir.join("ws_math.h").is_file());

    let host_c = tmp.path().join("ws_host.c");
    fs::write(
        &host_c,
        r#"#include <assert.h>
#include "ws_math.h"
int main(void) {
    assert(ws_square(7) == 49);
    return 0;
}
"#,
    )
    .expect("write ws_host.c");
    let host_exe = tmp.path().join("ws_host");
    compile_and_run_c(
        &[
            "-std=c11",
            "-Wall",
            "-Werror",
            &format!("-I{}", out_dir.display()),
            host_c.to_str().unwrap(),
            out_dir.join("libws_math.a").to_str().unwrap(),
            "-o",
            host_exe.to_str().unwrap(),
        ],
        &host_exe,
    );

    // Pure workspace root declaring `[c-library]` must be rejected cleanly.
    let bad_ws = tmp.path().join("bad_ws");
    fs::create_dir_all(&bad_ws).expect("create bad_ws");
    let bad_ws_manifest = bad_ws.join("project.toml");
    fs::write(
        &bad_ws_manifest,
        r#"schema = "koven.project"
version = 1

[workspace]
members = ["mathlib"]

[c-library]
kind = "static"
"#,
    )
    .expect("write bad ws manifest");
    let bad_out = kovenc(&[
        "build",
        "--workspace",
        bad_ws_manifest.to_str().unwrap(),
        "--member",
        "mathlib",
        "--c-library",
    ]);
    assert_eq!(bad_out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad_out.stderr)
            .contains("workspace c-library requires a root project"),
        "stderr: {}",
        String::from_utf8_lossy(&bad_out.stderr)
    );
}

#[test]
fn single_file_emit_pkg_config_and_validation_guardrails() {
    let tmp = TempDir::create("single-pc-guardrails");
    let src = tmp.path().join("calc.ko");
    fs::write(&src, "fun twice(x: Int): Int = x * 2\n").expect("write calc.ko");

    // 1. Single file with space-containing `--out-dir` and `--emit-pkg-config`.
    let spaced_dist = tmp.path().join("my dist");
    let out = kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "calc_pc",
        "--export",
        "twice",
        "--emit-pkg-config",
        "--out-dir",
        spaced_dist.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "single-file --emit-pkg-config failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let pc_path = spaced_dist.join("calc_pc.pc");
    assert!(pc_path.is_file());
    let pc_text = fs::read_to_string(&pc_path).expect("read pc");
    assert!(
        pc_text.contains("my\\ dist\n"),
        "expected space-escaped prefix in .pc:\n{pc_text}"
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("pkg_config:"),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );

    // 2. Guardrail rejections (exit code 2).
    let pc_blocking_dir = tmp.path().join("blocked_pc_dist");
    fs::create_dir_all(pc_blocking_dir.join("calc_pc.pc")).expect("create blocking .pc dir");

    let no_cfg_proj = tmp.path().join("no_cfg_proj");
    fs::create_dir_all(no_cfg_proj.join("src")).expect("create no_cfg_proj src");
    let no_cfg_manifest = no_cfg_proj.join("project.toml");
    fs::write(
        &no_cfg_manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "no_cfg"
language-version = "1"
source-roots = ["src"]
"#,
    )
    .expect("write no_cfg manifest");

    let bad_kind_proj = tmp.path().join("bad_kind_proj");
    fs::create_dir_all(bad_kind_proj.join("src")).expect("create bad_kind_proj src");
    let bad_kind_manifest = bad_kind_proj.join("project.toml");
    fs::write(
        &bad_kind_manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "bad_kind"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "cdylib"
"#,
    )
    .expect("write bad_kind manifest");

    let bad_outdir_proj = tmp.path().join("bad_outdir_proj");
    fs::create_dir_all(bad_outdir_proj.join("src")).expect("create bad_outdir_proj src");
    let bad_outdir_manifest = bad_outdir_proj.join("project.toml");
    fs::write(
        &bad_outdir_manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "bad_outdir"
language-version = "1"
source-roots = ["src"]

[c-library]
out-dir = "../escape"
"#,
    )
    .expect("write bad_outdir manifest");

    for (args, expected) in [
        (
            vec!["build", src.to_str().unwrap(), "--c-library"],
            "`--c-library` can only be used with `--project`",
        ),
        (
            vec![
                "build",
                "--project",
                no_cfg_manifest.to_str().unwrap(),
                "--c-library",
            ],
            "does not declare a `[c-library]` section",
        ),
        (
            vec![
                "build",
                "--project",
                no_cfg_manifest.to_str().unwrap(),
                "--c-library=true",
            ],
            "option `--c-library` does not take a value",
        ),
        (
            vec![
                "build",
                src.to_str().unwrap(),
                "--lib-kind",
                "static",
                "--lib-name",
                "calc_pc",
                "--export",
                "twice",
                "--emit-pkg-config=true",
                "--out-dir",
                spaced_dist.to_str().unwrap(),
            ],
            "option `--emit-pkg-config` does not take a value",
        ),
        (
            vec![
                "build",
                src.to_str().unwrap(),
                "--lib-kind",
                "static",
                "--lib-name",
                "calc_pc",
                "--header-name",
                "CALC_PC.PC",
                "--export",
                "twice",
                "--emit-pkg-config",
                "--out-dir",
                spaced_dist.to_str().unwrap(),
            ],
            "collides with pkg-config file `calc_pc.pc`",
        ),
        (
            vec![
                "build",
                src.to_str().unwrap(),
                "--lib-kind",
                "static",
                "--lib-name",
                "calc_pc",
                "--export",
                "twice",
                "--emit-pkg-config",
                "--out-dir",
                pc_blocking_dir.to_str().unwrap(),
            ],
            "pkg-config output path",
        ),
        (
            vec![
                "build",
                "--project",
                bad_kind_manifest.to_str().unwrap(),
                "--c-library",
            ],
            "invalid c-library.kind",
        ),
        (
            vec![
                "build",
                "--project",
                bad_outdir_manifest.to_str().unwrap(),
                "--c-library",
            ],
            "invalid c-library.out-dir",
        ),
    ] {
        let res = kovenc(&args);
        assert_eq!(
            res.status.code(),
            Some(2),
            "expected exit 2 for args={args:?}, got {:?}, stderr={}",
            res.status.code(),
            String::from_utf8_lossy(&res.stderr)
        );
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            stderr.contains(expected),
            "args={args:?}\nexpected `{expected}`\ngot:\n{stderr}"
        );
    }
}

#[test]
fn explicit_cli_flags_without_c_library_still_inherit_manifest_header_and_pkg_config() {
    let tmp = TempDir::create("explicit-cli-manifest-consistency");
    let proj_dir = tmp.path().join("cons_proj");
    let src_dir = proj_dir.join("src/api");
    fs::create_dir_all(&src_dir).expect("create src dir");

    let manifest = proj_dir.join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "cons_proj"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "cons_demo"
header-name = "cons_api.h"
out-dir = "dist_default"
pkg-config = true
exports = ["api.inc:cons_inc"]
"#,
    )
    .expect("write project.toml");

    fs::write(
        src_dir.join("ops.ko"),
        "package api\n\nfun inc(x: Int): Int = x + 1\n",
    )
    .expect("write ops.ko");

    let out_with_flag = tmp.path().join("dist_with_flag");
    let res_with_flag = kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
        "--lib-kind",
        "static",
        "--lib-name",
        "cons_demo",
        "--export",
        "api.inc:cons_inc",
        "--out-dir",
        out_with_flag.to_str().unwrap(),
    ]);
    assert!(
        res_with_flag.status.success(),
        "with --c-library failed:\n{}",
        String::from_utf8_lossy(&res_with_flag.stderr)
    );

    let out_all_explicit = tmp.path().join("dist_all_explicit");
    let res_all_explicit = kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "cons_demo",
        "--export",
        "api.inc:cons_inc",
        "--out-dir",
        out_all_explicit.to_str().unwrap(),
    ]);
    assert!(
        res_all_explicit.status.success(),
        "all explicit flags without --c-library failed:\n{}",
        String::from_utf8_lossy(&res_all_explicit.stderr)
    );

    // Both invocations must produce the exact same header filename and pkg-config file.
    for dir in [&out_with_flag, &out_all_explicit] {
        assert!(
            dir.join("libcons_demo.a").is_file(),
            "missing archive in {}",
            dir.display()
        );
        assert!(
            dir.join("cons_api.h").is_file(),
            "missing cons_api.h in {}",
            dir.display()
        );
        assert!(
            dir.join("cons_demo.pc").is_file(),
            "missing cons_demo.pc in {}",
            dir.display()
        );
        assert!(
            !dir.join("cons_demo.h").exists(),
            "unexpected default cons_demo.h in {}",
            dir.display()
        );
    }
    assert_eq!(
        fs::read_to_string(out_with_flag.join("cons_api.h")).expect("read header 1"),
        fs::read_to_string(out_all_explicit.join("cons_api.h")).expect("read header 2")
    );
}

#[test]
fn rejects_standard_header_shadowing_and_compiles_c11_when_header_renamed() {
    let tmp = TempDir::create("std-header-shadow");
    let src = tmp.path().join("flags.ko");
    fs::write(&src, "fun isNonEmpty(s: String): Boolean = s.length > 0\n").expect("write flags.ko");
    let dist = tmp.path().join("dist");

    for args in [
        vec![
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "stdbool",
            "--export",
            "isNonEmpty:flag_non_empty",
            "--out-dir",
            dist.to_str().unwrap(),
        ],
        vec![
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "my_flags",
            "--header-name",
            "stddef.h",
            "--export",
            "isNonEmpty:flag_non_empty",
            "--out-dir",
            dist.to_str().unwrap(),
        ],
        vec![
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "my_flags",
            "--header-name",
            "STDINT.H",
            "--export",
            "isNonEmpty:flag_non_empty",
            "--out-dir",
            dist.to_str().unwrap(),
        ],
    ] {
        let res = kovenc(&args);
        assert_eq!(res.status.code(), Some(2), "expected exit 2 for {args:?}");
        assert!(
            String::from_utf8_lossy(&res.stderr)
                .contains("must not shadow required C standard header"),
            "stderr: {}",
            String::from_utf8_lossy(&res.stderr)
        );
    }

    // Renaming the header via `--header-name` avoids shadowing `<stdbool.h>` and compiles cleanly in C11.
    let ok = kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "stdbool",
        "--header-name",
        "my_bool.h",
        "--export",
        "isNonEmpty:flag_non_empty",
        "--out-dir",
        dist.to_str().unwrap(),
    ]);
    assert!(
        ok.status.success(),
        "renamed header build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let host_c = tmp.path().join("host_bool.c");
    fs::write(
        &host_c,
        r#"#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "my_bool.h"

int main(void) {
    const uint8_t msg[] = "ok";
    assert(flag_non_empty(msg, 2) == true);
    assert(flag_non_empty(NULL, 0) == false);
    return 0;
}
"#,
    )
    .expect("write host_bool.c");
    let host_exe = tmp.path().join("host_bool");
    compile_and_run_c(
        &[
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            &format!("-I{}", dist.display()),
            host_c.to_str().unwrap(),
            dist.join("libstdbool.a").to_str().unwrap(),
            "-o",
            host_exe.to_str().unwrap(),
        ],
        &host_exe,
    );
}
