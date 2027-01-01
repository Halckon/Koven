//! End-to-end C ABI v0.7 test verifying `pkg-config` `.pc` escaping for `#`
//! and `$` characters in `--out-dir` and clean staging directory teardown.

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
            "koven-c-lib-v07-pcspec-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_pkg_config_escapes_hash_and_dollar_in_out_dir() {
    let dir = TempDir::create("hash-dollar");
    let src = dir.path().join("lib.ko");
    fs::write(&src, "fun answer(): Int { return 42 }\n").expect("write lib.ko");

    let out_dir = dir.path().join("dist #1 $v");
    let ok = run_kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "esc",
        "--header-name",
        "esc.h",
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--emit-pkg-config",
        "--export",
        "answer:c_answer",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let pc = fs::read_to_string(out_dir.join("esc.pc")).expect("read esc.pc");
    assert!(
        pc.contains(r"dist\ \#1\ $$v"),
        "expected escaped space, hash, and dollar in .pc prefix:\n{pc}"
    );
    let leftovers: Vec<_> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "leftover staging directories: {leftovers:?}"
    );
}
