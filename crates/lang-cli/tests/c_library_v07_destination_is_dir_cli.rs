//! End-to-end C ABI v0.7 tests verifying that packaging refuses to overwrite
//! a destination path that is a directory and cleans up staging directories.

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
            "koven-c-lib-v07-isdir-{prefix}-{}-{nanos}-{id}",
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

#[test]
fn cli_v07_rejects_directory_at_header_destination_and_cleans_stage_dir() {
    let dir = TempDir::create("header-dir");
    let src = dir.path().join("lib.ko");
    fs::write(&src, "fun ping(): Int { return 7 }\n").expect("write lib.ko");

    let out_dir = dir.path().join("dist");
    let blocking_header_dir = out_dir.join("demo.h");
    fs::create_dir_all(&blocking_header_dir).expect("create blocking header dir");
    let sentinel = blocking_header_dir.join("keep.txt");
    fs::write(&sentinel, "do-not-delete").expect("write sentinel");

    let out = run_kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "demo",
        "--header-name",
        "demo.h",
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--export",
        "ping",
    ]);
    assert_ne!(
        out.status.code(),
        Some(0),
        "build must fail when destination header path is a directory"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("`--c-library` can only be used"),
        "expected packaging failure, got CLI usage error:\n{stderr}"
    );
    assert!(
        blocking_header_dir.is_dir(),
        "existing directory at header path must remain intact"
    );
    assert_eq!(
        fs::read_to_string(&sentinel).expect("read sentinel"),
        "do-not-delete"
    );
    assert!(
        !out_dir.join("libdemo.a").exists(),
        "archive must not be committed when header destination is a directory"
    );

    let leftovers: Vec<_> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "staging directories must be cleaned up on failure: {leftovers:?}"
    );
}
