//! Concurrent POSIX `pthread` stress test for C ABI v0.5:
//! Verifies that opaque handle alloc/mutate/free, `inout String` stack slots,
//! and read-only callback trampoline context slots have zero shared mutable global state.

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
            "koven-c-lib-v05-conc-{prefix}-{}-{nanos}-{id}",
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

const CONC_KOVEN_SRC: &str = r#"
class Counter(var value: Int)

fun newCounter(init: Int): Counter = Counter(init)

fun incCount(inout c: Counter, delta: Int) {
    c.value = c.value + delta
}

fun applyCount(c: Counter, f: (Int) -> Int): Int = f(c.value)

fun appendTag(inout s: String): Int {
    s = s + ":ok"
    return s.length
}
"#;

const C11_CONC_HOST: &str = r#"
#include "v05_conc.h"
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define NUM_THREADS 4
#define ITERS 500

typedef struct {
    int32_t tid;
    int32_t mult;
    int32_t err;
} WorkerArg;

static int32_t thread_cb(int32_t x, void *ud) {
    const WorkerArg *w = (const WorkerArg *)ud;
    return x * w->mult + w->tid;
}

static void *worker(void *raw) {
    WorkerArg *w = (WorkerArg *)raw;
    for (int32_t i = 0; i < ITERS; i++) {
        int32_t base = w->tid * 1000 + i;
        Koven_Counter *c = c_new_counter(base);
        if (c == NULL) {
            w->err = 1;
            return NULL;
        }
        c_inc_count(&c, 7);
        int32_t got = c_apply_count(c, thread_cb, w);
        Counter_free(c);
        int32_t expected = (base + 7) * w->mult + w->tid;
        if (got != expected) {
            w->err = 2;
            return NULL;
        }

        uint8_t buf[16] = "t";
        size_t len = 1;
        int32_t out_len = -1;
        int32_t rc = c_append_tag(buf, sizeof(buf), &len, &out_len);
        if (rc != 0 || len != 4 || out_len != 4 || memcmp(buf, "t:ok", 4) != 0) {
            w->err = 3;
            return NULL;
        }
    }
    return NULL;
}

int main(void) {
    pthread_t threads[NUM_THREADS];
    WorkerArg args[NUM_THREADS];
    for (int i = 0; i < NUM_THREADS; i++) {
        args[i].tid = i + 1;
        args[i].mult = (i + 2) * 3;
        args[i].err = 0;
        if (pthread_create(&threads[i], NULL, worker, &args[i]) != 0) {
            fprintf(stderr, "pthread_create failed\n");
            return 1;
        }
    }
    for (int i = 0; i < NUM_THREADS; i++) {
        if (pthread_join(threads[i], NULL) != 0) {
            fprintf(stderr, "pthread_join failed\n");
            return 2;
        }
        if (args[i].err != 0) {
            fprintf(stderr, "worker %d failed with err=%d\n", i, args[i].err);
            return 3;
        }
    }
    printf("c11_v05_conc ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_concurrent_handles_callbacks_and_inout_string() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_conc.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CONC_KOVEN_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_conc",
            "--out-dir",
            dist_str,
            "--export",
            "newCounter:c_new_counter",
            "--export",
            "incCount:c_inc_count",
            "--export",
            "applyCount:c_apply_count",
            "--export",
            "appendTag:c_append_tag",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 concurrency build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CONC_HOST).expect("write host.c");

    let c_static_exe = dir.path().join("c_static");
    let cc_static = Command::new("cc")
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
        .arg(dist.join("libv05_conc.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v05_conc ok"
    );

    let c_shared_exe = dir.path().join("c_shared");
    let cc_shared = Command::new("cc")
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
        .arg("-lv05_conc")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(cc_shared.status.success());
    let run_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c11_v05_conc ok"
    );
}
