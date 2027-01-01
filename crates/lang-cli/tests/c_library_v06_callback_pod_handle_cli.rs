//! End-to-end CLI tests for C ABI v0.6 read-only callbacks accepting:
//! - POD value class structs (`const Point *`, including `Boolean` field conversion)
//! - Borrowed opaque resource handles (`const Koven_Counter *`)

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
            "koven-c-lib-v06-cb-pod-handle-{prefix}-{}-{nanos}-{id}",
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
value class Metric(val value: Int, val active: Boolean)

class Counter(var base: Int)

fun makeCounter(base: Int): Counter {
    return Counter(base)
}

fun counterBase(c: Counter): Int {
    return c.base
}

fun evalMetric(m: Metric, c: Counter, cb: (Metric, Counter, Int) -> Int): Int {
    return cb(m, c, 5)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_pod_handle.h"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

static int32_t score_cb(const Metric *m, const Koven_Counter *c, int32_t bonus, void *user_data) {
    int32_t mult = *(const int32_t *)user_data;
    int32_t active_weight = m->active ? 10 : 0;
    return (m->value + c_counter_base(c) + active_weight) * mult + bonus;
}

int main(void) {
    Koven_Counter *c = c_make_counter(20);
    if (c == NULL) {
        return 1;
    }

    int32_t mult = 2;
    Metric m_active = { 7, true };
    int32_t r1 = c_eval_metric(&m_active, c, score_cb, &mult);
    // (7 + 20 + 10) * 2 + 5 = 79
    if (r1 != 79) {
        fprintf(stderr, "r1 mismatch: %d\n", r1);
        Counter_free(c);
        return 2;
    }

    // Dirty bool byte (2) normalized to true in wrapper, emitted back as 0/1 to callback
    Metric m_dirty = { 7, false };
    uint8_t *raw_active = ((uint8_t *)&m_dirty) + offsetof(Metric, active);
    *raw_active = 2;
    int32_t r2 = c_eval_metric(&m_dirty, c, score_cb, &mult);
    if (r2 != 79) {
        fprintf(stderr, "r2 mismatch: %d\n", r2);
        Counter_free(c);
        return 3;
    }

    Metric m_off = { 7, false };
    int32_t r3 = c_eval_metric(&m_off, c, score_cb, &mult);
    // (7 + 20 + 0) * 2 + 5 = 59
    if (r3 != 59) {
        fprintf(stderr, "r3 mismatch: %d\n", r3);
        Counter_free(c);
        return 4;
    }

    Counter_free(c);
    printf("c11_v06_cb_pod_handle ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_with_pod_and_opaque_handle() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v06_cb_pod_handle.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, KOVEN_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v06_cb_pod_handle",
            "--out-dir",
            dist_str,
            "--export",
            "makeCounter:c_make_counter",
            "--export",
            "counterBase:c_counter_base",
            "--export",
            "evalMetric:c_eval_metric",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v06_cb_pod_handle.h")).expect("read header");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_eval_metric(const Metric *arg0, const Koven_Counter *arg1, int32_t (*arg2_fn)(const Metric *, const Koven_Counter *, int32_t, void *user_data), void *arg2_data);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    let exe = dir.path().join("c_shared");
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
        .arg("-lv06_cb_pod_handle")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run_ok = Command::new(&exe).output().expect("run C11 shared");
    assert_eq!(
        run_ok.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout).trim(),
        "c11_v06_cb_pod_handle ok"
    );
}
