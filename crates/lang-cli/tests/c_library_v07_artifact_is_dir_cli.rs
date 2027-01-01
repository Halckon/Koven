//! End-to-end C ABI v0.7 test verifying that when the artifact destination path
//! is an existing directory, packaging fails cleanly, preserves any existing header,
//! and removes `.koven-stage-*` temporary directories.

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
            "koven-c-lib-v07-artdir-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_rejects_directory_at_artifact_destination_and_preserves_prior_header() {
    let dir = TempDir::create("artifact-dir");
    let src = dir.path().join("lib.ko");
    fs::write(&src, "fun ping(): Int { return 7 }\n").expect("write lib.ko");

    let out_dir = dir.path().join("dist");
    let blocking_artifact_dir = out_dir.join("libdemo.a");
    fs::create_dir_all(&blocking_artifact_dir).expect("create blocking artifact dir");
    let sentinel = blocking_artifact_dir.join("keep.txt");
    fs::write(&sentinel, "artifact-dir-sentinel").expect("write sentinel");

    let prior_header = out_dir.join("demo.h");
    fs::write(&prior_header, "/* prior header v1 */\n").expect("write prior header");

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
        "build must fail when artifact destination path is a directory"
    );
    assert!(
        blocking_artifact_dir.is_dir(),
        "existing directory at artifact path must remain intact"
    );
    assert_eq!(
        fs::read_to_string(&sentinel).expect("read sentinel"),
        "artifact-dir-sentinel"
    );
    assert_eq!(
        fs::read_to_string(&prior_header).expect("read prior header"),
        "/* prior header v1 */\n",
        "prior header must remain untouched when artifact destination is a directory"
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
