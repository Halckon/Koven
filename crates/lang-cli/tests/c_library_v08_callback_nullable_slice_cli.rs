//! End-to-end v0.8 test for synchronous borrowed callbacks receiving nullable
//! slice views (`List<Int>?` and `List<Point>?`) from both C11 and C++17.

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
            "koven-c-lib-v08-cb-opt-slice-{prefix}-{}-{nanos}-{id}",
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

fun inspectOptInts(xs: List<Int>?, cb: (List<Int>?) -> Int): Int {
    return cb(xs)
}

fun inspectOptPoints(pts: List<Point>?, cb: (List<Point>?) -> Int): Int {
    return cb(pts)
}
"#;

const C11_HOST: &str = r#"
#include "v08_cb_opt_slice.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

static int32_t sum_ints_cb(const int32_t *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *(const int32_t *)user_data;
    if (!present) {
        return fallback;
    }
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) {
        acc += ptr[i];
    }
    return acc;
}

static int32_t sum_points_cb(const Point *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *(const int32_t *)user_data;
    if (!present) {
        return fallback;
    }
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) {
        acc += ptr[i].x + ptr[i].y;
    }
    return acc;
}

int main(void) {
    int32_t fallback = -99;
    assert(c_inspect_opt_ints(NULL, 0, false, sum_ints_cb, &fallback) == -99);
    assert(c_inspect_opt_ints(NULL, 0, true, sum_ints_cb, &fallback) == 0);
    int32_t ints[] = { 4, 5, 6 };
    assert(c_inspect_opt_ints(ints, 3, true, sum_ints_cb, &fallback) == 15);

    assert(c_inspect_opt_points(NULL, 0, false, sum_points_cb, &fallback) == -99);
    assert(c_inspect_opt_points(NULL, 0, true, sum_points_cb, &fallback) == 0);
    Point pts[] = { { 2, 3 }, { 7, 8 } };
    assert(c_inspect_opt_points(pts, 2, true, sum_points_cb, &fallback) == 20);

    printf("c11_v08_cb_opt_slice ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v08_cb_opt_slice.h"
#include <cassert>
#include <cstdint>
#include <iostream>
#include <optional>
#include <vector>

static int32_t cpp_ints_cb(const int32_t *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *static_cast<const int32_t *>(user_data);
    std::optional<std::vector<int32_t>> data;
    if (present) {
        data = std::vector<int32_t>(ptr, ptr + len);
    }
    if (!data.has_value()) {
        return fallback;
    }
    int32_t acc = 0;
    for (int32_t v : *data) acc += v;
    return acc;
}

static int32_t cpp_points_cb(const Point *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *static_cast<const int32_t *>(user_data);
    if (!present) return fallback;
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) acc += ptr[i].x + ptr[i].y;
    return acc;
}

int main() {
    int32_t fallback = -77;
    assert(c_inspect_opt_ints(nullptr, 0, false, cpp_ints_cb, &fallback) == -77);
    assert(c_inspect_opt_ints(nullptr, 0, true, cpp_ints_cb, &fallback) == 0);
    int32_t ints[] = { 1, 2, 3, 4 };
    assert(c_inspect_opt_ints(ints, 4, true, cpp_ints_cb, &fallback) == 10);

    assert(c_inspect_opt_points(nullptr, 0, false, cpp_points_cb, &fallback) == -77);
    Point pts[] = { { 10, 20 } };
    assert(c_inspect_opt_points(pts, 1, true, cpp_points_cb, &fallback) == 30);

    std::cout << "cpp17_v08_cb_opt_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_v08_callback_nullable_slice_view_c11_and_cpp17() {
    let dir = TempDir::create("both");
    let ko = dir.path().join("v08_cb_opt_slice.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_cb_opt_slice",
        "--out-dir",
        dist_str,
        "--export",
        "inspectOptInts:c_inspect_opt_ints",
        "--export",
        "inspectOptPoints:c_inspect_opt_points",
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
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv08_cb_opt_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v08_cb_opt_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe_cpp = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv08_cb_opt_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v08_cb_opt_slice ok"
    );
}
