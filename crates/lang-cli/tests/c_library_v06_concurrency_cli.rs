//! Multi-threaded POSIX `pthread` stress test for C ABI v0.6:
//! 4 threads x 500 iterations exercising `inout String` returning opaque handle,
//! read-only callbacks with `String` view + POD (`Boolean` dirty byte) + opaque handle.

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
            "koven-c-lib-v06-mt-{prefix}-{}-{nanos}-{id}",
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
value class Tag(val weight: Int, val enabled: Boolean)

class Worker(var id: Int)

fun openWorker(inout label: String, id: Int): Worker {
    label = label + ":rdy"
    return Worker(id)
}

fun workerId(w: Worker): Int {
    return w.id
}

fun inspectWorker(w: Worker, tag: Tag, note: String, cb: (String, Tag, Worker) -> Int): Int {
    return cb(note, tag, w)
}
"#;

const C11_MT_HOST: &str = r#"
#include "v06_mt.h"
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

static int32_t inspect_cb(const uint8_t *note, size_t len, const Tag *t, const Koven_Worker *w, void *user_data) {
    int32_t tid = *(const int32_t *)user_data;
    if (len != 4 || memcmp(note, "ping", 4) != 0) {
        return -1;
    }
    return c_worker_id(w) + t->weight + (t->enabled ? 100 : 0) + tid;
}

static void *run_thread(void *arg) {
    WorkerCtx *ctx = (WorkerCtx *)arg;
    for (int32_t i = 0; i < 500; i++) {
        uint8_t buf[16];
        memcpy(buf, "wrk", 3);
        size_t len = 3;
        Koven_Worker *w = NULL;
        int32_t st = c_open_worker(buf, sizeof(buf), &len, i, &w);
        if (st != 0 || len != 7 || memcmp(buf, "wrk:rdy", 7) != 0 || w == NULL) {
            return NULL;
        }
        Tag t = { 5, false };
        uint8_t *raw_en = ((uint8_t *)&t) + offsetof(Tag, enabled);
        *raw_en = (i & 1) ? 3 : 0;
        int32_t got = c_inspect_worker(w, &t, (const uint8_t *)"ping", 4, inspect_cb, &ctx->tid);
        int32_t exp = i + 5 + ((i & 1) ? 100 : 0) + ctx->tid;
        Worker_free(w);
        if (got != exp) {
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
    printf("c11_v06_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v06_concurrency_stress() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v06_mt.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, KOVEN_SRC).expect("write source");

    let out = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v06_mt",
        "--out-dir",
        dist.to_str().unwrap(),
        "--export",
        "openWorker:c_open_worker",
        "--export",
        "workerId:c_worker_id",
        "--export",
        "inspectWorker:c_inspect_worker",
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
        .arg("-lv06_mt")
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
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "c11_v06_mt ok");
}
