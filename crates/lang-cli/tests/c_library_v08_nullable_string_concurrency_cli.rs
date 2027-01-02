//! Multi-threaded `pthread` stress test for v0.8 nullable String view parameters (`String?`)
//! across exported functions, `inout String`, `String?` returns (`0/1/2/3`), and callbacks.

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
            "koven-c-lib-v08-opt-str-mt-{prefix}-{}-{nanos}-{id}",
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
fun processOpt(inout log: String, s: String?, cb: (String?) -> Int): String? {
    val n = cb(s)
    if (s != null && n >= 0) {
        log = log + ":" + s
        return "" + s
    }
    log = log + ":null"
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_str_mt.h"
#include <assert.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t check_cb(const uint8_t *ptr, size_t len, bool present, void *user_data) {
    (void)user_data;
    if (!present) {
        return -1;
    }
    assert(ptr != NULL || len == 0);
    return (int32_t)len;
}

static void *worker(void *arg) {
    int tid = *(const int *)arg;
    char word[16];
    int wn = snprintf(word, sizeof(word), "t%d", tid);
    assert(wn > 0);
    for (int i = 0; i < 500; ++i) {
        uint8_t log[32] = "w";
        size_t llen = 1;
        uint8_t out[16];
        size_t olen = 0;
        if (i % 3 == 0) {
            assert(c_process_opt(log, sizeof(log), &llen, NULL, 0, false, check_cb, NULL, out, sizeof(out), &olen) == 2);
            assert(llen == 6 && memcmp(log, "w:null", 6) == 0);
        } else if (i % 3 == 1) {
            assert(c_process_opt(log, sizeof(log), &llen, NULL, 0, true, check_cb, NULL, out, sizeof(out), &olen) == 0);
            assert(llen == 2 && memcmp(log, "w:", 2) == 0 && olen == 0);
        } else {
            assert(c_process_opt(log, sizeof(log), &llen, (const uint8_t *)word, (size_t)wn, true, check_cb, NULL, out, sizeof(out), &olen) == 0);
            assert(llen == (size_t)(2 + wn) && olen == (size_t)wn && memcmp(out, word, (size_t)wn) == 0);
        }
    }
    return NULL;
}

int main(void) {
    pthread_t threads[4];
    int tids[4] = { 1, 2, 3, 4 };
    for (int i = 0; i < 4; ++i) {
        assert(pthread_create(&threads[i], NULL, worker, &tids[i]) == 0);
    }
    for (int i = 0; i < 4; ++i) {
        assert(pthread_join(threads[i], NULL) == 0);
    }
    printf("c11_v08_opt_str_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_string_view_concurrency() {
    let dir = TempDir::create("mt");
    let ko = dir.path().join("v08_opt_str_mt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_opt_str_mt",
        "--out-dir",
        dist_str,
        "--export",
        "processOpt:c_process_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host_mt");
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
        .arg("-lv08_opt_str_mt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 mt host");
    assert!(cc.status.success());
    let run = Command::new(&exe).output().expect("run C11 mt host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 mt run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v08_opt_str_mt ok"
    );
}
