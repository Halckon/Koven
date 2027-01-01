//! End-to-end C ABI v0.7 tests for nested relative `--out-dir` creation and
//! clean pre-flight rejection of missing `--export` function names.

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
            "koven-c-lib-v07-nested-{prefix}-{}-{nanos}-{id}",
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

fn run_kovenc_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("spawn kovenc")
}

#[test]
fn cli_v07_nested_relative_out_dir_and_missing_export_rejection() {
    let dir = TempDir::create("relative");
    fs::write(dir.path().join("mod.ko"), "fun okVal(): Int { return 9 }\n").expect("write mod.ko");

    // 1. Missing export name must fail cleanly without creating output artifacts.
    let bad = run_kovenc_in(
        dir.path(),
        &[
            "build",
            "mod.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "rel",
            "--out-dir",
            "missing_out",
            "--export",
            "doesNotExist",
        ],
    );
    assert_ne!(bad.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("doesNotExist"),
        "stderr should name the missing export function:\n{stderr}"
    );
    assert!(!dir.path().join("missing_out/librel.a").exists());

    // 2. Nested relative --out-dir must be created automatically and contain artifacts.
    let ok = run_kovenc_in(
        dir.path(),
        &[
            "build",
            "mod.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "rel",
            "--header-name",
            "rel.h",
            "--out-dir",
            "build/nested/c_dist",
            "--export",
            "okVal:c_ok_val",
        ],
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "nested relative build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let dist = dir.path().join("build/nested/c_dist");
    assert!(dist.join("librel.a").exists());
    assert!(dist.join("rel.h").exists());
    let hdr = fs::read_to_string(dist.join("rel.h")).expect("read rel.h");
    assert!(hdr.contains("c_ok_val"), "header missing alias:\n{hdr}");
}
