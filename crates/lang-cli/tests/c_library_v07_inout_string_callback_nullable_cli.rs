//! End-to-end v0.7 test combining `inout String`, a read-only callback returning `String?`,
//! and an exported `String?` return (`0/1/2/3` bitmask status codes), verifying full C -> Koven
//! -> C callback (`String?`) -> Koven -> C round-trips with multi-byte UTF-8 and `user_data`.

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
            "koven-c-lib-v07-io-cb-opt-{prefix}-{}-{nanos}-{id}",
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
fun resolveWithLog(inout log: String, code: Int, cb: (Int) -> String?): String? {
    val res = cb(code)
    if (res != null) {
        log = log + ":hit"
        return res
    }
    log = log + ":miss"
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v07_io_cb_opt.h"
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    const char *prefix;
} CbCtx;

static int32_t lookup_cb(int32_t code, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data) {
    const CbCtx *ctx = (const CbCtx *)user_data;
    if (code < 0) {
        return 2;
    }
    char msg[64];
    int n = snprintf(msg, sizeof(msg), "%s:%d", ctx->prefix, code);
    assert(n > 0);
    size_t len = (size_t)n;
    *out_len = len;
    if (out_cap < len) {
        return 1;
    }
    memcpy(out_ptr, msg, len);
    return 0;
}

int main(void) {
    CbCtx ctx = { "你好" };

    /* 0: hit, both fit */
    uint8_t log0[16] = "s";
    size_t l0 = 1;
    uint8_t out0[32];
    size_t o0 = 0;
    assert(c_resolve_with_log(log0, sizeof(log0), &l0, 7, lookup_cb, &ctx, out0, sizeof(out0), &o0) == 0);
    assert(l0 == 5 && memcmp(log0, "s:hit", 5) == 0);
    assert(o0 == 8 && memcmp(out0, "你好:7", 8) == 0);

    /* 1: hit, return too small */
    uint8_t log1[16] = "s";
    size_t l1 = 1;
    uint8_t out1[2];
    size_t o1 = 0;
    assert(c_resolve_with_log(log1, sizeof(log1), &l1, 7, lookup_cb, &ctx, out1, sizeof(out1), &o1) == 1);
    assert(l1 == 5 && memcmp(log1, "s:hit", 5) == 0);
    assert(o1 == 8);

    /* 2: miss, inout fits, out_len untouched */
    uint8_t log2[16] = "s";
    size_t l2 = 1;
    size_t o2 = 0xabcd;
    assert(c_resolve_with_log(log2, sizeof(log2), &l2, -1, lookup_cb, &ctx, NULL, 0, &o2) == 2);
    assert(l2 == 6 && memcmp(log2, "s:miss", 6) == 0);
    assert(o2 == 0xabcd);

    /* 3: miss, inout too small, out_len untouched */
    uint8_t log3[2] = { 's', 0 };
    size_t l3 = 1;
    size_t o3 = 0x1234;
    assert(c_resolve_with_log(log3, sizeof(log3), &l3, -1, lookup_cb, &ctx, NULL, 0, &o3) == 3);
    assert(l3 == 6);
    assert(o3 == 0x1234);

    printf("c11_v07_io_cb_opt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_with_nullable_string_callback() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v07_io_cb_opt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_cb_opt",
        "--out-dir",
        dist_str,
        "--export",
        "resolveWithLog:c_resolve_with_log",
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
        .arg("-lv07_io_cb_opt")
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
        "c11_v07_io_cb_opt ok"
    );
}
