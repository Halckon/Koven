//! End-to-end CLI tests for `--project <project.toml> --lib-kind static|shared` C ABI v0.1 builds.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "koven-c-lib-project-{label}-{}-{}",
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

fn kovenc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
}

fn cc_path() -> &'static str {
    if Path::new("/usr/bin/cc").exists() {
        "/usr/bin/cc"
    } else {
        "cc"
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
}

fn create_sample_project(root: &Path) -> PathBuf {
    let manifest = root.join("project.toml");
    write_file(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"projmath\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &root.join("src/math/Ops.ko"),
        r#"package math

const val BASE: Int = 100

private fun secretStep(x: Int): Int {
    return x + 1
}

fun addScaled(a: Int, b: Int): Int {
    return secretStep(a) + b + BASE
}
"#,
    );
    write_file(
        &root.join("src/api/Entry.ko"),
        r#"package api

import math.addScaled

fun compute(a: Int, b: Int): Int {
    return addScaled(a, b) * 2
}

fun noop(): Unit {
}
"#,
    );
    manifest
}

#[test]
fn cli_builds_multi_file_project_static_and_shared_c_libraries_and_links_c11_host() {
    let temp = TempDir::new("e2e");
    let manifest = create_sample_project(temp.path());

    // 1. Build static library (.a) from multi-file project
    let static_out = temp.path().join("out-static");
    let static_build = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "projmath",
            "--export",
            "api.compute:proj_compute",
            "--export",
            "math.addScaled:proj_add_scaled",
            "--export",
            "api.noop:proj_noop",
            "--out-dir",
            static_out.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc build --project --lib-kind static");
    assert!(
        static_build.status.success(),
        "project static build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&static_build.stdout),
        String::from_utf8_lossy(&static_build.stderr)
    );

    let archive = static_out.join("libprojmath.a");
    let header = static_out.join("projmath.h");
    assert!(archive.is_file(), "missing {}", archive.display());
    assert!(header.is_file(), "missing {}", header.display());

    let header_text = fs::read_to_string(&header).expect("read header");
    assert!(
        header_text.contains("int32_t proj_compute(int32_t"),
        "unexpected header:\n{header_text}"
    );
    assert!(
        header_text.contains("int32_t proj_add_scaled(int32_t"),
        "unexpected header:\n{header_text}"
    );
    assert!(
        header_text.contains("void proj_noop(void);"),
        "unexpected header:\n{header_text}"
    );

    // Verify symbol whitelist via nm -gU
    let nm_static = Command::new("nm")
        .args(["-gU", archive.to_str().unwrap()])
        .output()
        .expect("run nm -gU on archive");
    assert!(nm_static.status.success());
    let nm_static_text = String::from_utf8_lossy(&nm_static.stdout);
    let mut exported = nm_static_text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let first = parts.next()?;
            let second = parts.next()?;
            let third = parts.next()?;
            if second == "T" || first == "T" {
                Some(third.trim_start_matches('_').to_owned())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    exported.sort();
    assert_eq!(
        exported,
        vec![
            "proj_add_scaled".to_owned(),
            "proj_compute".to_owned(),
            "proj_noop".to_owned(),
        ],
        "unexpected global defined symbols in project static archive:\n{nm_static_text}"
    );

    // Compile and run C11 host against static library
    let host_c = temp.path().join("host.c");
    write_file(
        &host_c,
        r#"#include <stdint.h>
#include <stdio.h>
#include "projmath.h"

int main(void) {
    proj_noop();
    int32_t s = proj_add_scaled(10, 20);
    int32_t c = proj_compute(10, 20);
    if (s != 131) {
        fprintf(stderr, "unexpected s: %d\n", s);
        return 1;
    }
    if (c != 262) {
        fprintf(stderr, "unexpected c: %d\n", c);
        return 2;
    }
    printf("ok:%d:%d\n", s, c);
    return 0;
}
"#,
    );

    let static_exe = temp.path().join("host-static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            static_out.to_str().unwrap(),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            static_exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile static host");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&static_exe).output().expect("run static host");
    assert!(run_static.status.success());
    assert_eq!(String::from_utf8_lossy(&run_static.stdout), "ok:131:262\n");

    // 2. Build shared library (.dylib / .so) from the same multi-file project
    let shared_out = temp.path().join("out-shared");
    let shared_build = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "shared",
            "--lib-name",
            "projmath",
            "--export",
            "api.compute:proj_compute",
            "--export",
            "math.addScaled:proj_add_scaled",
            "--export",
            "api.noop:proj_noop",
            "--out-dir",
            shared_out.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc build --project --lib-kind shared");
    assert!(
        shared_build.status.success(),
        "project shared build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&shared_build.stdout),
        String::from_utf8_lossy(&shared_build.stderr)
    );

    let shared_exe = temp.path().join("host-shared");
    let rpath_flag = format!("-Wl,-rpath,{}", shared_out.display());
    let cc_shared = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            shared_out.to_str().unwrap(),
            host_c.to_str().unwrap(),
            "-L",
            shared_out.to_str().unwrap(),
            "-lprojmath",
            &rpath_flag,
            "-o",
            shared_exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile shared host");
    assert!(
        cc_shared.status.success(),
        "C11 shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&shared_exe).output().expect("run shared host");
    assert!(run_shared.status.success());
    assert_eq!(String::from_utf8_lossy(&run_shared.stdout), "ok:131:262\n");

    // 3. Failed rebuild (exporting a private function) must preserve existing static artifacts
    let archive_before = fs::read(&archive).expect("read archive before failed rebuild");
    let header_before = fs::read(&header).expect("read header before failed rebuild");
    let private_attempt = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "projmath",
            "--export",
            "math.secretStep:proj_secret",
            "--out-dir",
            static_out.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc private export attempt");
    assert!(
        !private_attempt.status.success(),
        "exporting a private function must fail"
    );
    assert!(
        String::from_utf8_lossy(&private_attempt.stderr).contains("private"),
        "expected private error, got: {}",
        String::from_utf8_lossy(&private_attempt.stderr)
    );
    assert_eq!(
        fs::read(&archive).expect("read archive after failed rebuild"),
        archive_before
    );
    assert_eq!(
        fs::read(&header).expect("read header after failed rebuild"),
        header_before
    );
}

#[test]
fn cli_rejects_invalid_project_library_export_and_flag_combinations() {
    let temp = TempDir::new("rejections");
    let manifest = create_sample_project(temp.path());
    let out_dir = temp.path().join("out");

    // Qualified export without explicit `:c_name`
    let missing_c_name = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "projmath",
            "--export",
            "api.compute",
            "--out-dir",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc missing explicit c_name");
    assert!(!missing_c_name.status.success());
    assert!(
        String::from_utf8_lossy(&missing_c_name.stderr).contains("explicit C symbol name"),
        "got: {}",
        String::from_utf8_lossy(&missing_c_name.stderr)
    );

    // `--source-root` combined with `--project`
    let source_root_conflict = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--source-root",
            temp.path().to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "projmath",
            "--export",
            "api.compute:proj_compute",
            "--out-dir",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc with --project and --source-root");
    assert!(!source_root_conflict.status.success());
    assert!(
        String::from_utf8_lossy(&source_root_conflict.stderr)
            .contains("cannot be combined with `--project`"),
        "got: {}",
        String::from_utf8_lossy(&source_root_conflict.stderr)
    );

    // Nonexistent project export selector
    let missing_fn = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "projmath",
            "--export",
            "math.doesNotExist:proj_missing",
            "--out-dir",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc with missing selector");
    assert!(!missing_fn.status.success());
    assert!(
        String::from_utf8_lossy(&missing_fn.stderr).contains("was not found"),
        "got: {}",
        String::from_utf8_lossy(&missing_fn.stderr)
    );
}

#[test]
fn cli_builds_workspace_member_with_dependency_as_c_library_and_checks_binary_metadata() {
    let temp = TempDir::new("workspace");
    let ws_manifest = temp.path().join("project.toml");
    write_file(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"core\", \"facade\"]\n",
    );
    write_file(
        &temp.path().join("core/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"core\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &temp.path().join("core/src/core/Math.ko"),
        r#"package core

public fun triple(x: Int): Int {
    return x * 3
}
"#,
    );
    write_file(
        &temp.path().join("facade/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"facade\"\nsource-roots = [\"src\"]\n\n[dependencies]\ncore = { path = \"../core\" }\n",
    );
    write_file(
        &temp.path().join("facade/src/facade/Api.ko"),
        r#"package facade

import core.triple

fun calc(a: Int, b: Int): Int {
    return triple(a) + b
}
"#,
    );

    let out_dir = temp.path().join("dist");
    for kind in ["static", "shared"] {
        let built = kovenc()
            .args([
                "build",
                "--workspace",
                ws_manifest.to_str().unwrap(),
                "--member",
                "facade",
                "--lib-kind",
                kind,
                "--lib-name",
                "wsfacade",
                "--export",
                "facade.calc:ws_calc",
                "--out-dir",
                out_dir.to_str().unwrap(),
            ])
            .output()
            .expect("run kovenc --workspace --member --lib-kind");
        assert!(
            built.status.success(),
            "workspace {kind} build failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let archive = out_dir.join("libwsfacade.a");
    let shared = out_dir.join(if cfg!(target_os = "macos") {
        "libwsfacade.dylib"
    } else {
        "libwsfacade.so"
    });
    assert!(archive.is_file());
    assert!(shared.is_file());

    // On macOS, verify Mach-O install_name (@rpath/libwsfacade.dylib) and DWARF without fake main.
    if cfg!(target_os = "macos") {
        let otool = Command::new("otool")
            .args(["-D", shared.to_str().unwrap()])
            .output()
            .expect("run otool -D");
        assert!(otool.status.success());
        let otool_text = String::from_utf8_lossy(&otool.stdout);
        assert!(
            otool_text.contains("@rpath/libwsfacade.dylib"),
            "unexpected install_name:\n{otool_text}"
        );

        let dwarf = Command::new("dwarfdump")
            .arg(&archive)
            .output()
            .expect("run dwarfdump");
        assert!(dwarf.status.success());
        let dwarf_text = String::from_utf8_lossy(&dwarf.stdout);
        assert!(
            dwarf_text.contains("DW_TAG_compile_unit"),
            "missing DWARF compile unit in workspace library"
        );
        assert!(
            !dwarf_text.contains("DW_AT_name\t(\"main\")"),
            "workspace library DWARF must not synthesize main"
        );
    }

    // Verify symbol whitelist (only ws_calc, no core::triple or main).
    let nm = Command::new("nm")
        .args(["-gU", shared.to_str().unwrap()])
        .output()
        .expect("run nm -gU on shared lib");
    assert!(nm.status.success());
    let nm_text = String::from_utf8_lossy(&nm.stdout);
    let exported = nm_text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let first = parts.next()?;
            let second = parts.next()?;
            let third = parts.next()?;
            if second == "T" || first == "T" {
                Some(third.trim_start_matches('_').to_owned())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        exported,
        vec!["ws_calc".to_owned()],
        "nm output:\n{nm_text}"
    );

    // Link and run C11 host against both static and shared workspace libraries.
    let host_c = temp.path().join("ws_host.c");
    write_file(
        &host_c,
        r#"#include <stdio.h>
#include "wsfacade.h"

int main(void) {
    int32_t v = ws_calc(7, 5);
    if (v != 26) {
        fprintf(stderr, "unexpected: %d\n", v);
        return 1;
    }
    printf("ws:%d\n", v);
    return 0;
}
"#,
    );
    let exe_static = temp.path().join("ws_host_static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            out_dir.to_str().unwrap(),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            exe_static.to_str().unwrap(),
        ])
        .output()
        .expect("link workspace static host");
    assert!(
        cc_static.status.success(),
        "workspace static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static");
    assert!(run_static.status.success());
    assert_eq!(String::from_utf8_lossy(&run_static.stdout), "ws:26\n");

    let exe_shared = temp.path().join("ws_host_shared");
    let rpath = format!("-Wl,-rpath,{}", out_dir.display());
    let cc_shared = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            out_dir.to_str().unwrap(),
            host_c.to_str().unwrap(),
            "-L",
            out_dir.to_str().unwrap(),
            "-lwsfacade",
            &rpath,
            "-o",
            exe_shared.to_str().unwrap(),
        ])
        .output()
        .expect("link workspace shared host");
    assert!(
        cc_shared.status.success(),
        "workspace shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&exe_shared).output().expect("run shared");
    assert!(run_shared.status.success());
    assert_eq!(String::from_utf8_lossy(&run_shared.stdout), "ws:26\n");
}

#[test]
fn cli_project_inplace_rebuild_replaces_artifacts_json_diagnostics_preserve_and_unknown_member_fails()
 {
    let temp = TempDir::new("rebuild-and-errors");
    let manifest = create_sample_project(temp.path());
    let out_dir = temp.path().join("dist");

    let build_project = |kind: &str, global_args: &[&str]| {
        let mut cmd = kovenc();
        cmd.args(global_args);
        cmd.args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            kind,
            "--lib-name",
            "projmath",
            "--export",
            "api.compute:proj_compute",
            "--export",
            "math.addScaled:proj_add_scaled",
            "--out-dir",
            out_dir.to_str().unwrap(),
        ]);
        cmd.output().expect("run kovenc project library build")
    };

    let assert_no_stage_dirs = |dir: &Path| {
        let leftovers: Vec<_> = fs::read_dir(dir)
            .expect("read dist dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover stage directories: {leftovers:?}"
        );
    };

    // 1. Initial build with BASE = 100.
    for kind in ["static", "shared"] {
        let out = build_project(kind, &[]);
        assert!(
            out.status.success(),
            "initial {kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_no_stage_dirs(&out_dir);

    // 2. Update BASE = 200 and rebuild in place into the same --out-dir.
    write_file(
        &temp.path().join("src/math/Ops.ko"),
        r#"package math

const val BASE: Int = 200

private fun secretStep(x: Int): Int {
    return x + 1
}

fun addScaled(a: Int, b: Int): Int {
    return secretStep(a) + b + BASE
}
"#,
    );
    for kind in ["static", "shared"] {
        let out = build_project(kind, &[]);
        assert!(
            out.status.success(),
            "in-place {kind} rebuild failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_no_stage_dirs(&out_dir);

    let archive = out_dir.join("libprojmath.a");
    let header = out_dir.join("projmath.h");
    let host_c = temp.path().join("rebuild_host.c");
    write_file(
        &host_c,
        r#"#include <stdint.h>
#include <stdio.h>
#include "projmath.h"

int main(void) {
    int32_t s = proj_add_scaled(10, 20);
    int32_t c = proj_compute(10, 20);
    if (s != 231 || c != 462) {
        fprintf(stderr, "unexpected: s=%d c=%d\n", s, c);
        return 1;
    }
    printf("rebuilt:%d:%d\n", s, c);
    return 0;
}
"#,
    );

    let exe_static = temp.path().join("rebuilt-static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            out_dir.to_str().unwrap(),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            exe_static.to_str().unwrap(),
        ])
        .output()
        .expect("link rebuilt static host");
    assert!(
        cc_static.status.success(),
        "rebuilt static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static");
    assert!(run_static.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout),
        "rebuilt:231:462\n"
    );

    let exe_shared = temp.path().join("rebuilt-shared");
    let rpath = format!("-Wl,-rpath,{}", out_dir.display());
    let cc_shared = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            out_dir.to_str().unwrap(),
            host_c.to_str().unwrap(),
            "-L",
            out_dir.to_str().unwrap(),
            "-lprojmath",
            &rpath,
            "-o",
            exe_shared.to_str().unwrap(),
        ])
        .output()
        .expect("link rebuilt shared host");
    assert!(
        cc_shared.status.success(),
        "rebuilt shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&exe_shared).output().expect("run shared");
    assert!(run_shared.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout),
        "rebuilt:231:462\n"
    );

    // 3. Frontend type error with --message-format=json exits 1, emits JSON Lines, and preserves dist.
    let archive_before = fs::read(&archive).expect("read archive before json error");
    let header_before = fs::read(&header).expect("read header before json error");
    write_file(
        &temp.path().join("src/api/Entry.ko"),
        r#"package api

fun compute(a: Int, b: Int): Int {
    return "not-an-int"
}
"#,
    );
    let json_fail = build_project("static", &["--message-format=json"]);
    assert_eq!(
        json_fail.status.code(),
        Some(1),
        "expected exit 1 on frontend error, got: {:?}\nstderr: {}",
        json_fail.status.code(),
        String::from_utf8_lossy(&json_fail.stderr)
    );
    let stderr_text = String::from_utf8_lossy(&json_fail.stderr);
    let json_lines: Vec<&str> = stderr_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert!(
        !json_lines.is_empty(),
        "expected JSON Lines diagnostic on stderr"
    );
    for line in &json_lines {
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "expected JSON object line, got: {line}"
        );
    }
    assert!(
        stderr_text.contains("\"message\""),
        "expected diagnostic message field in JSON stderr:\n{stderr_text}"
    );
    assert_eq!(
        fs::read(&archive).expect("read archive after json error"),
        archive_before
    );
    assert_eq!(
        fs::read(&header).expect("read header after json error"),
        header_before
    );
    assert_no_stage_dirs(&out_dir);

    // 4. Unknown --workspace --member exits 2 and does not create --out-dir.
    let ws_root = temp.path().join("ws-unknown");
    let ws_manifest = ws_root.join("project.toml");
    write_file(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"core\"]\n",
    );
    write_file(
        &ws_root.join("core/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"core\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &ws_root.join("core/src/core/Lib.ko"),
        "package core\n\nfun id(x: Int): Int = x\n",
    );
    let fresh_out = temp.path().join("never-created-dist");
    let unknown_member = kovenc()
        .args([
            "build",
            "--workspace",
            ws_manifest.to_str().unwrap(),
            "--member",
            "nonexistent",
            "--lib-kind",
            "static",
            "--lib-name",
            "badws",
            "--export",
            "core.id:ws_id",
            "--out-dir",
            fresh_out.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc with unknown workspace member");
    assert_eq!(
        unknown_member.status.code(),
        Some(2),
        "expected exit 2 on unknown workspace member, stderr:\n{}",
        String::from_utf8_lossy(&unknown_member.stderr)
    );
    assert!(
        String::from_utf8_lossy(&unknown_member.stderr).contains("unknown workspace member"),
        "unexpected stderr:\n{}",
        String::from_utf8_lossy(&unknown_member.stderr)
    );
    assert!(
        !fresh_out.exists(),
        "unknown workspace member must not create output directory"
    );
}
