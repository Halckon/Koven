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
