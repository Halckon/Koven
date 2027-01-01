//! End-to-end CLI test co-linking two independent C ABI v0.5 static libraries
//! (each with its own opaque handle, `inout String`, and read-only callback trampoline)
//! into a single C11 executable to verify zero internal symbol collisions.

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
            "koven-c-lib-v05-colink-{prefix}-{}-{nanos}-{id}",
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

const LEFT_SRC: &str = r#"
class LeftBox(var value: Int)

fun makeLeft(v: Int): LeftBox = LeftBox(v)

fun applyLeft(b: LeftBox, f: (Int) -> Int): Int = f(b.value)

fun appendLeft(inout s: String) {
    s = s + ":L"
}
"#;

const RIGHT_SRC: &str = r#"
class RightBox(var value: Int)

fun makeRight(v: Int): RightBox = RightBox(v)

fun applyRight(b: RightBox, f: (Int) -> Int): Int = f(b.value)

fun appendRight(inout s: String) {
    s = s + ":R"
}
"#;

const C11_COLINK_HOST: &str = r#"
#include "v05_left.h"
#include "v05_right.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t scale(int32_t x, void *ud) {
    return x * (*(const int32_t *)ud);
}

int main(void) {
    Koven_LeftBox *l = left_make(6);
    Koven_RightBox *r = right_make(7);
    int32_t mult_l = 10;
    int32_t mult_r = 100;

    int32_t vl = left_apply(l, scale, &mult_l);
    int32_t vr = right_apply(r, scale, &mult_r);
    LeftBox_free(l);
    RightBox_free(r);
    if (vl != 60 || vr != 700) {
        fprintf(stderr, "colink callback mismatch: vl=%d vr=%d\n", vl, vr);
        return 1;
    }

    uint8_t buf[16] = "ok";
    size_t len = 2;
    if (left_append(buf, sizeof(buf), &len) != 0) {
        return 2;
    }
    if (right_append(buf, sizeof(buf), &len) != 0) {
        return 3;
    }
    if (len != 6 || memcmp(buf, "ok:L:R", 6) != 0) {
        fprintf(stderr, "colink inout string mismatch: len=%zu\n", len);
        return 4;
    }

    printf("c11_v05_colink ok\n");
    return 0;
}
"#;

#[test]
fn two_independent_v05_static_libraries_colink_cleanly() {
    let dir = TempDir::create("two-libs");
    let left_src = dir.path().join("left.ko");
    let right_src = dir.path().join("right.ko");
    let dist = dir.path().join("dist");
    fs::write(&left_src, LEFT_SRC).expect("write left.ko");
    fs::write(&right_src, RIGHT_SRC).expect("write right.ko");

    let dist_str = dist.to_str().unwrap();

    let out_left = run_kovenc(&[
        "build",
        left_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v05_left",
        "--out-dir",
        dist_str,
        "--export",
        "makeLeft:left_make",
        "--export",
        "applyLeft:left_apply",
        "--export",
        "appendLeft:left_append",
    ]);
    assert_eq!(
        out_left.status.code(),
        Some(0),
        "left build failed:\n{}",
        String::from_utf8_lossy(&out_left.stderr)
    );

    let out_right = run_kovenc(&[
        "build",
        right_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v05_right",
        "--out-dir",
        dist_str,
        "--export",
        "makeRight:right_make",
        "--export",
        "applyRight:right_apply",
        "--export",
        "appendRight:right_append",
    ]);
    assert_eq!(
        out_right.status.code(),
        Some(0),
        "right build failed:\n{}",
        String::from_utf8_lossy(&out_right.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_COLINK_HOST).expect("write host.c");

    let exe = dir.path().join("c_colink");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg(dist.join("libv05_left.a"))
        .arg(dist.join("libv05_right.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 colink");
    assert!(
        cc.status.success(),
        "C11 colink failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run C11 colink");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v05_colink ok"
    );
}
