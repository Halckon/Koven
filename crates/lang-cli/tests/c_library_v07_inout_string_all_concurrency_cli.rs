//! Multi-threaded POSIX `pthread` stress test for C ABI v0.7 `inout String`
//! across `String`, `String?`, and `Int?` returns: 4 threads x 500 iterations
//! exercising `0/1/2/3` status codes and concurrent buffer-too-small retries.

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
            "koven-c-lib-v07-io-mt-{prefix}-{}-{nanos}-{id}",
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
fun mtStr(inout s: String): String {
    val ret = "r:" + s
    s = s + "!"
    return ret
}

fun mtOptStr(inout s: String, give: Boolean): String? {
    s = s + ":o"
    if (give) {
        return "✓"
    }
    return null
}

fun mtOptInt(inout s: String, give: Boolean, v: Int): Int? {
    s = s + ":n"
    if (give) {
        return v
    }
    return null
}
"#;

const C11_MT_HOST: &str = r#"
#include "v07_io_mt.h"
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    int32_t tid;
    int32_t ok;
} WorkerCtx;

static void *run_thread(void *arg) {
    WorkerCtx *ctx = (WorkerCtx *)arg;
    for (int32_t i = 0; i < 500; i++) {
        /* 1) inout String -> String */
        uint8_t s0[16] = "ab";
        size_t l0 = 2;
        uint8_t o0[16];
        size_t ol0 = 0;
        if (c_mt_str(s0, sizeof(s0), &l0, o0, sizeof(o0), &ol0) != 0) {
            return NULL;
        }
        if (l0 != 3 || memcmp(s0, "ab!", 3) != 0 || ol0 != 4 || memcmp(o0, "r:ab", 4) != 0) {
            return NULL;
        }

        /* 2) inout String -> String? (0/1/2/3) */
        bool give = (i & 1) == 0;
        bool small = (i & 2) != 0;
        uint8_t s1[16] = "x";
        size_t l1 = 1;
        size_t cap1 = small ? 1 : sizeof(s1);
        uint8_t o1[8];
        size_t cap_o1 = small ? 1 : sizeof(o1);
        size_t ol1 = 0x55;
        int32_t st1 = c_mt_opt_str(s1, cap1, &l1, give, o1, cap_o1, &ol1);
        int32_t exp1 = (small ? 1 : 0) | (give ? 0 : 2);
        if (st1 != exp1 || l1 != 3) {
            return NULL;
        }
        if (!give && ol1 != 0x55) {
            return NULL;
        }
        if (give && (ol1 != 3 || (!small && memcmp(o1, "✓", 3) != 0))) {
            return NULL;
        }

        /* 3) inout String -> Int? (0/1/2/3) */
        uint8_t s2[16] = "z";
        size_t l2 = 1;
        size_t cap2 = small ? 1 : sizeof(s2);
        int32_t iv = -77;
        int32_t st2 = c_mt_opt_int(s2, cap2, &l2, give, ctx->tid * 1000 + i, &iv);
        if (st2 != exp1 || l2 != 3) {
            return NULL;
        }
        if (give ? (iv != ctx->tid * 1000 + i) : (iv != -77)) {
            return NULL;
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
    printf("c11_v07_io_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_all_returns_concurrency() {
    let dir = TempDir::create("mt");
    let ko = dir.path().join("v07_io_mt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_mt",
        "--out-dir",
        dist_str,
        "--export",
        "mtStr:c_mt_str",
        "--export",
        "mtOptStr:c_mt_opt_str",
        "--export",
        "mtOptInt:c_mt_opt_int",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_MT_HOST).expect("write host.c");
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
            "-pthread",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_io_mt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 mt host");
    assert!(
        cc.status.success(),
        "C11 mt link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 mt");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 mt run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_io_mt ok"
    );
}
