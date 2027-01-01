//! End-to-end C ABI v0.7 tests for multi-alias exports, duplicate export symbol rejection,
//! and source-file overwrite protection via `--header-name`.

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
            "koven-c-lib-v07-alias-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_exports_multiple_aliases_and_rejects_duplicate_and_ko_header_overwrite() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("alias.ko");
    fs::write(
        &ko,
        "fun add(a: Int, b: Int): Int { return a + b }\nfun sub(a: Int, b: Int): Int { return a - b }\n",
    )
    .expect("write source");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    // Multi-alias export of the same Koven function.
    let ok = run_kovenc(&[
        "build",
        ko_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "alias_demo",
        "--out-dir",
        dist_str,
        "--export",
        "add:c_add_first",
        "--export",
        "add:c_add_second",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "multi-alias build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        r#"
#include "alias_demo.h"
#include <stdio.h>
int main(void) {
    if (c_add_first(3, 4) != 7) return 1;
    if (c_add_second(10, 20) != 30) return 2;
    printf("v07_alias ok\n");
    return 0;
}
"#,
    )
    .expect("write host.c");
    let exe = dir.path().join("host");
    let cc = Command::new("cc")
        .args(["-std=c11", "-O0", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&dist)
        .arg(&host_c)
        .arg(dist.join("libalias_demo.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "v07_alias ok");

    // Duplicate public C symbol must fail fast with exit code 2.
    let dup = run_kovenc(&[
        "build",
        ko_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "dup_demo",
        "--out-dir",
        dist_str,
        "--export",
        "add:c_same",
        "--export",
        "sub:c_same",
    ]);
    assert_eq!(dup.status.code(), Some(2), "duplicate export must exit 2");

    // `--header-name` ending in `.ko` / `.KO` must be rejected to prevent source overwrite.
    for bad_hdr in ["alias.ko", "ALIAS.KO"] {
        let ov = run_kovenc(&[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "ov_demo",
            "--header-name",
            bad_hdr,
            "--out-dir",
            dist_str,
            "--export",
            "add:c_add",
        ]);
        assert_eq!(
            ov.status.code(),
            Some(2),
            "header name {bad_hdr} must fail with exit code 2"
        );
    }
}
