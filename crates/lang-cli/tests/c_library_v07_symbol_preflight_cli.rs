//! End-to-end C ABI v0.7 pre-flight diagnostic tests:
//! - Missing `--lib-kind` when library flags are present reports `missing --lib-kind` (exit 2)
//! - Reserved C11/C++17 keywords, `main`, `koven_*`, `__*`, and `<stdint.h>` macros
//!   are rejected before touching the output directory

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
            "koven-c-lib-v07-sympf-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_reports_missing_lib_kind_and_rejects_reserved_export_symbols() {
    let dir = TempDir::create("preflight");
    let ko = dir.path().join("pf.ko");
    fs::write(&ko, "fun ok(): Int { return 0 }\n").expect("write source");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let missing_kind = run_kovenc(&[
        "build",
        ko_str,
        "--lib-name",
        "pf_demo",
        "--out-dir",
        dist_str,
        "--export",
        "ok:c_ok",
    ]);
    assert_eq!(missing_kind.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&missing_kind.stderr);
    assert!(
        stderr.contains("missing --lib-kind"),
        "expected `missing --lib-kind` message, got:\n{stderr}"
    );

    for bad_export in [
        "ok:_Static_assert",
        "ok:namespace",
        "ok:main",
        "ok:koven_init",
        "ok:__reserved",
        "ok:INT32_MAX",
    ] {
        let out = run_kovenc(&[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "pf_demo",
            "--out-dir",
            dist_str,
            "--export",
            bad_export,
        ]);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit code 2 for --export {bad_export}, got {:?}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !dist.exists(),
        "pre-flight rejected exports must fail before touching output dir"
    );
}
