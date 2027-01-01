//! End-to-end C ABI v0.7 tests for collision-resistant header guards, pkg-config
//! generation with comma + space output directories, and newly reserved libc symbol rejection.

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
            "koven-c-lib-v07-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_distinguishes_foo_dash_and_foo_under_header_guards_and_rejects_libc_symbol() {
    let dir = TempDir::create("guards");
    let ko_a = dir.path().join("a.ko");
    let ko_b = dir.path().join("b.ko");
    fs::write(&ko_a, "fun addA(x: Int): Int { return x + 10 }\n").expect("write a.ko");
    fs::write(&ko_b, "fun addB(x: Int): Int { return x + 20 }\n").expect("write b.ko");

    let dist_comma = dir.path().join("dist, a b");
    let dist_str = dist_comma.to_str().unwrap();

    let out_a = run_kovenc(&[
        "build",
        ko_a.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "foo-bar",
        "--emit-pkg-config",
        "--out-dir",
        dist_str,
        "--export",
        "addA:c_add_a",
    ]);
    assert_eq!(
        out_a.status.code(),
        Some(0),
        "foo-bar build failed:\n{}",
        String::from_utf8_lossy(&out_a.stderr)
    );

    let out_b = run_kovenc(&[
        "build",
        ko_b.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "foo_bar",
        "--out-dir",
        dist_str,
        "--export",
        "addB:c_add_b",
    ]);
    assert_eq!(
        out_b.status.code(),
        Some(0),
        "foo_bar build failed:\n{}",
        String::from_utf8_lossy(&out_b.stderr)
    );

    let hdr_a = fs::read_to_string(dist_comma.join("foo-bar.h")).expect("read foo-bar.h");
    let hdr_b = fs::read_to_string(dist_comma.join("foo_bar.h")).expect("read foo_bar.h");
    let guard_a = hdr_a.lines().next().expect("guard a");
    let guard_b = hdr_b.lines().next().expect("guard b");
    assert_ne!(guard_a, guard_b, "header guards must not collide");

    let pc_a = fs::read_to_string(dist_comma.join("foo-bar.pc")).expect("read foo-bar.pc");
    assert!(pc_a.contains("dist,\\ a\\ b"), "{pc_a}");
    assert!(pc_a.contains("Libs: ${libdir}/libfoo-bar.a"), "{pc_a}");

    // Both headers must coexist cleanly in a single C11 translation unit.
    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        r#"
#include "foo-bar.h"
#include "foo_bar.h"
#include <stdio.h>
int main(void) {
    if (c_add_a(5) != 15) return 1;
    if (c_add_b(5) != 25) return 2;
    printf("v07_guards_and_pc ok\n");
    return 0;
}
"#,
    )
    .expect("write host.c");

    let exe = dir.path().join("host");
    let cc = Command::new("cc")
        .args(["-std=c11", "-O0", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&dist_comma)
        .arg(&host_c)
        .arg(dist_comma.join("libfoo-bar.a"))
        .arg(dist_comma.join("libfoo_bar.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v07_guards_and_pc ok"
    );

    // Newly reserved libc symbol `strdup` must be rejected.
    let bad = run_kovenc(&[
        "build",
        ko_a.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "bad_sym",
        "--out-dir",
        dist_str,
        "--export",
        "addA:strdup",
    ]);
    assert_ne!(bad.status.code(), Some(0), "strdup export must fail");
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("strdup") && stderr.contains("conflict"),
        "unexpected stderr:\n{stderr}"
    );
}
