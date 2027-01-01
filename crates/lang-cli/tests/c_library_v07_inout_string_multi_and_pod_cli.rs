//! End-to-end v0.7 test for multiple `inout String` parameters combined with `String`,
//! `String?`, and `Int?` returns: verifies left-to-right writeback, partial overflow
//! (only the fitting parameter is written back while both lengths are exact), and `0/1/2/3` codes.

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
            "koven-c-lib-v07-multi-io-{prefix}-{}-{nanos}-{id}",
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

const SOURCE_KO: &str = r#"
fun joinAndTag(inout a: String, inout b: String, emit: Boolean): String? {
    val joined = a + "+" + b
    a = a + ":A"
    b = b + ":BBB"
    if (emit) {
        return joined
    }
    return null
}

fun swapTagLen(inout a: String, inout b: String, give: Boolean): Int? {
    val total = a.length + b.length
    a = a + "1"
    b = b + "222"
    if (give) {
        return total
    }
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v07_multi_io.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* 1) All fit, present -> 0 */
    uint8_t a0[16] = "x";
    uint8_t b0[16] = "y";
    size_t la0 = 1, lb0 = 1;
    uint8_t out0[16];
    size_t lo0 = 0;
    assert(c_join_and_tag(a0, sizeof(a0), &la0, b0, sizeof(b0), &lb0, true, out0, sizeof(out0), &lo0) == 0);
    assert(la0 == 3 && memcmp(a0, "x:A", 3) == 0);
    assert(lb0 == 5 && memcmp(b0, "y:BBB", 5) == 0);
    assert(lo0 == 3 && memcmp(out0, "x+y", 3) == 0);

    /* 2) a fits, b overflows, return null -> 3 (a written, b length exact, out_len untouched) */
    uint8_t a1[16] = "x";
    uint8_t b1[2] = { 'y', 0 };
    size_t la1 = 1, lb1 = 1;
    size_t lo1 = 0xfeed;
    assert(c_join_and_tag(a1, sizeof(a1), &la1, b1, sizeof(b1), &lb1, false, NULL, 0, &lo1) == 3);
    assert(la1 == 3 && memcmp(a1, "x:A", 3) == 0);
    assert(lb1 == 5);
    assert(lo1 == 0xfeed);

    /* 3) a fits, b fits, return overflows -> 1 */
    uint8_t a2[16] = "hi";
    uint8_t b2[16] = "ok";
    size_t la2 = 2, lb2 = 2;
    uint8_t out2[2];
    size_t lo2 = 0;
    assert(c_join_and_tag(a2, sizeof(a2), &la2, b2, sizeof(b2), &lb2, true, out2, sizeof(out2), &lo2) == 1);
    assert(la2 == 4 && memcmp(a2, "hi:A", 4) == 0);
    assert(lb2 == 6 && memcmp(b2, "ok:BBB", 6) == 0);
    assert(lo2 == 5);

    /* 4) swapTagLen: partial overflow + Int? present -> 1, out_val written */
    uint8_t a3[16] = "ab";
    uint8_t b3[2] = { 'c', 'd' };
    size_t la3 = 2, lb3 = 2;
    int32_t total = -1;
    assert(c_swap_tag_len(a3, sizeof(a3), &la3, b3, sizeof(b3), &lb3, true, &total) == 1);
    assert(la3 == 3 && memcmp(a3, "ab1", 3) == 0);
    assert(lb3 == 5);
    assert(total == 4);

    /* 5) swapTagLen: all fit + Int? null -> 2, out_val untouched */
    uint8_t a4[16] = "ab";
    uint8_t b4[16] = "cd";
    size_t la4 = 2, lb4 = 2;
    int32_t sentinel = 777;
    assert(c_swap_tag_len(a4, sizeof(a4), &la4, b4, sizeof(b4), &lb4, false, &sentinel) == 2);
    assert(la4 == 3 && memcmp(a4, "ab1", 3) == 0);
    assert(lb4 == 5 && memcmp(b4, "cd222", 5) == 0);
    assert(sentinel == 777);

    printf("c11_v07_multi_io ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_multi_inout_string_with_nullable_returns() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v07_multi_io.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_multi_io",
        "--out-dir",
        dist_str,
        "--export",
        "joinAndTag:c_join_and_tag",
        "--export",
        "swapTagLen:c_swap_tag_len",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host");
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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_multi_io")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_multi_io ok"
    );
}
