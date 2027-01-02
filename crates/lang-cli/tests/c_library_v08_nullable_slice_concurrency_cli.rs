//! Multi-threaded pthread stress test for v0.8 nullable slice views
//! (`List<Int>?`, `List<Point>?`) combined with `String?`, `inout String`,
//! and `List<Int>?` callbacks.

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
            "koven-c-lib-v08-opt-slice-mt-{prefix}-{}-{nanos}-{id}",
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
value class Point(val x: Int, val y: Int)

fun stressSliceMix(
    xs: List<Int>?,
    pts: List<Point>?,
    label: String?,
    inout log: String,
    cb: (List<Int>?) -> Int
): Int {
    var acc = cb(xs)
    if (pts != null) {
        for (p in pts) {
            acc = acc + p.x + p.y
        }
    }
    if (label != null) {
        log = log + ":" + label
    } else {
        log = log + ":null"
    }
    return acc
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_slice_mt.h"
#include <assert.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t sum_cb(const int32_t *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *(const int32_t *)user_data;
    if (!present) {
        return fallback;
    }
    int32_t total = 0;
    for (size_t i = 0; i < len; ++i) {
        total += ptr[i];
    }
    return total;
}

static void *worker(void *arg) {
    int tid = *(const int *)arg;
    int32_t fallback = -10;
    int32_t ints[] = { tid, tid + 1, tid + 2 };
    Point pts[] = { { 1, 2 }, { 3, 4 } };
    const uint8_t lbl[] = "ok";

    for (int i = 0; i < 500; ++i) {
        uint8_t log[32] = "t";
        size_t len = 1;
        int32_t r = 0;
        switch (i % 4) {
        case 0:
            assert(c_stress_slice_mix(ints, 3, true, pts, 2, true, lbl, 2, true, log, sizeof(log), &len, sum_cb, &fallback, &r) == 0);
            assert(r == (3 * tid + 3) + 10);
            assert(len == 4 && memcmp(log, "t:ok", 4) == 0);
            break;
        case 1:
            assert(c_stress_slice_mix(NULL, 0, false, pts, 2, true, NULL, 0, false, log, sizeof(log), &len, sum_cb, &fallback, &r) == 0);
            assert(r == 0);
            assert(len == 6 && memcmp(log, "t:null", 6) == 0);
            break;
        case 2:
            assert(c_stress_slice_mix(NULL, 0, true, NULL, 0, true, NULL, 0, true, log, sizeof(log), &len, sum_cb, &fallback, &r) == 0);
            assert(r == 0);
            assert(len == 2 && memcmp(log, "t:", 2) == 0);
            break;
        default: {
            uint8_t bogus[4] = { 0xff, 0x02, 0xfe, 0x03 };
            assert(c_stress_slice_mix(
                (const int32_t *)(bogus + 1), 999, false,
                (const Point *)(bogus + 1), 888, false,
                bogus, 777, false,
                log, sizeof(log), &len,
                sum_cb, &fallback, &r
            ) == 0);
            assert(r == -10);
            assert(len == 6 && memcmp(log, "t:null", 6) == 0);
            break;
        }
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
    printf("c11_v08_opt_slice_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_slice_pthread_stress() {
    let dir = TempDir::create("mt");
    let ko = dir.path().join("v08_opt_slice_mt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_opt_slice_mt",
        "--out-dir",
        dist_str,
        "--export",
        "stressSliceMix:c_stress_slice_mix",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe_c = dir.path().join("host_c");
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
        .arg("-lv08_opt_slice_mt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 pthread host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe_c).output().expect("run pthread host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v08_opt_slice_mt ok"
    );
}
