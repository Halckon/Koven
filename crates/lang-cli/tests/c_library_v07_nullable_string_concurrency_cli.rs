//! Multi-threaded POSIX `pthread` stress test for C ABI v0.7 `String?`:
//! 4 threads x 500 iterations exercising exported `String?` returns
//! (`0=ok`, `1=buffer_too_small` retry, `2=null` leaving `*out_len` untouched)
//! and read-only callbacks returning `String?` (`0`/`1`/`2`) with multi-byte UTF-8.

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
            "koven-c-lib-v07-optstr-mt-{prefix}-{}-{nanos}-{id}",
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

const KOVEN_SRC: &str = r#"
fun resolveOpt(code: Int, cb: (Int) -> String?): String? {
    return cb(code)
}
"#;

const C11_MT_HOST: &str = r#"
#include "v07_optstr_mt.h"
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    int32_t tid;
    int32_t ok;
} WorkerCtx;

static int32_t opt_cb(int32_t code, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data) {
    int32_t tid = *(const int32_t *)user_data;
    int32_t mode = code % 4;
    if (mode == 0) {
        return 2;
    }
    if (mode == 1) {
        *out_len = 0;
        return 0;
    }
    char msg[64];
    int n = (mode == 2)
        ? snprintf(msg, sizeof(msg), "t%d-%d", tid, code)
        : snprintf(msg, sizeof(msg), "你好-%d-%d", tid, code);
    if (n < 0) {
        return 3;
    }
    size_t len = (size_t)n;
    *out_len = len;
    if (out_cap < len) {
        return 1;
    }
    if (len > 0) {
        memcpy(out_ptr, msg, len);
    }
    return 0;
}

static void *run_thread(void *arg) {
    WorkerCtx *ctx = (WorkerCtx *)arg;
    for (int32_t i = 0; i < 500; i++) {
        int32_t mode = i % 4;
        uint8_t small[4];
        size_t out_len = 0x55aa;
        int32_t st = c_resolve_opt(i, opt_cb, &ctx->tid, small, sizeof(small), &out_len);
        if (mode == 0) {
            if (st != 2 || out_len != 0x55aa) {
                return NULL;
            }
            continue;
        }
        if (mode == 1) {
            if (st != 0 || out_len != 0) {
                return NULL;
            }
            continue;
        }
        char expected[64];
        int n = (mode == 2)
            ? snprintf(expected, sizeof(expected), "t%d-%d", ctx->tid, i)
            : snprintf(expected, sizeof(expected), "你好-%d-%d", ctx->tid, i);
        size_t exp_len = (size_t)n;
        if (exp_len <= sizeof(small)) {
            if (st != 0 || out_len != exp_len || memcmp(small, expected, exp_len) != 0) {
                return NULL;
            }
        } else {
            if (st != 1 || out_len != exp_len) {
                return NULL;
            }
            uint8_t big[64];
            size_t len2 = 0;
            int32_t st2 = c_resolve_opt(i, opt_cb, &ctx->tid, big, sizeof(big), &len2);
            if (st2 != 0 || len2 != exp_len || memcmp(big, expected, exp_len) != 0) {
                return NULL;
            }
        }
    }
    ctx->ok = 1;
    return NULL;
}

int main(void) {
    pthread_t threads[4];
    WorkerCtx ctxs[4];
    for (int i = 0; i < 4; i++) {
        ctxs[i].tid = i + 1;
        ctxs[i].ok = 0;
        if (pthread_create(&threads[i], NULL, run_thread, &ctxs[i]) != 0) {
            return 1;
        }
    }
    for (int i = 0; i < 4; i++) {
        pthread_join(threads[i], NULL);
        if (!ctxs[i].ok) {
            fprintf(stderr, "thread %d failed\n", i);
            return 2;
        }
    }
    printf("c11_v07_optstr_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_nullable_string_concurrency_stress() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v07_optstr_mt.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, KOVEN_SRC).expect("write source");

    let out = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_optstr_mt",
        "--out-dir",
        dist.to_str().unwrap(),
        "--export",
        "resolveOpt:c_resolve_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_MT_HOST).expect("write host.c");

    let exe = dir.path().join("c_mt");
    let dist_str = dist.to_str().unwrap();
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-pthread",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_optstr_mt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 optstr mt host");
    assert!(
        cc.status.success(),
        "C11 optstr mt link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run C11 optstr mt");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 optstr mt run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_optstr_mt ok"
    );
}
