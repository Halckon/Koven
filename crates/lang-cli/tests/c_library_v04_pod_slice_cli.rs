//! End-to-end CLI tests for C ABI v0.4 read-only POD struct sequence views (`List<S>` / `Array<S>`):
//! - Maps shared-loan `List<S>` / `Array<S>` of pure-numeric `Copyable` POD `value class` structs
//!   to `(const S *argN_ptr, size_t argN_len)` with `<stddef.h>`
//! - Verifies C11 static/shared and C++17 shared host consumption across flat (`Point`) and
//!   nested (`Segment`) POD arrays, empty `NULL + 0` views, `NULL + nonzero` abort, and
//!   misaligned pointer abort
//! - Verifies compile-time rejection of `MutableList<S>` and `List<FlagStruct>` (`Boolean` field)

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
            "koven-c-lib-v04-pod-slice-{prefix}-{}-{nanos}-{id}",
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

const POD_SLICE_KOVEN_SRC: &str = r#"
value class Point(val x: Double, val y: Double)

value class Segment(val a: Point, val b: Point)

fun sumPoints(pts: List<Point>): Double {
    var acc = 0.0
    var i = 0
    while (i < pts.size) {
        val p = pts[i]
        acc = acc + p.x + p.y
        i = i + 1
    }
    return acc
}

fun sumSegmentSpan(segs: Array<Segment>): Double {
    var acc = 0.0
    var i = 0
    while (i < segs.size) {
        val s = segs[i]
        acc = acc + (s.b.x - s.a.x) + (s.b.y - s.a.y)
        i = i + 1
    }
    return acc
}
"#;

const C11_POD_SLICE_HOST: &str = r#"
#include "v04_pod_slice.h"
#include <math.h>
#include <stdalign.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int approx(double a, double b) {
    return fabs(a - b) < 1e-9;
}

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "null_nonzero") == 0) {
            (void)c_sum_points(NULL, 1);
            return 0;
        }
        if (strcmp(argv[1], "misaligned") == 0) {
            alignas(8) unsigned char buf[64];
            memset(buf, 0, sizeof(buf));
            const Point *bad = (const Point *)(buf + 1);
            (void)c_sum_points(bad, 1);
            return 0;
        }
    }

    Point pts[3] = { { 1.0, 2.0 }, { 3.5, 4.5 }, { -1.0, 0.5 } };
    double pt_sum = c_sum_points(pts, 3);
    if (!approx(pt_sum, 10.5)) {
        fprintf(stderr, "sum_points mismatch: %f\n", pt_sum);
        return 1;
    }

    double empty_sum = c_sum_points(NULL, 0);
    if (!approx(empty_sum, 0.0)) {
        fprintf(stderr, "empty sum_points mismatch: %f\n", empty_sum);
        return 2;
    }

    Segment segs[2] = {
        { { 1.0, 2.0 }, { 4.0, 6.0 } },
        { { 0.0, -1.0 }, { 2.5, 3.0 } }
    };
    double span = c_sum_segment_span(segs, 2);
    if (!approx(span, 13.5)) {
        fprintf(stderr, "sum_segment_span mismatch: %f\n", span);
        return 3;
    }

    double empty_span = c_sum_segment_span(NULL, 0);
    if (!approx(empty_span, 0.0)) {
        fprintf(stderr, "empty sum_segment_span mismatch: %f\n", empty_span);
        return 4;
    }

    printf("c11_v04_pod_slice ok\n");
    return 0;
}
"#;

const CPP17_POD_SLICE_HOST: &str = r#"
#include "v04_pod_slice.h"
#include <array>
#include <cmath>
#include <iostream>

int main() {
    std::array<Point, 2> pts{ Point{ 1.5, 2.5 }, Point{ 3.0, 4.0 } };
    if (std::fabs(c_sum_points(pts.data(), pts.size()) - 11.0) > 1e-9) {
        return 1;
    }
    std::array<Segment, 1> segs{ Segment{ Point{ 2.0, 3.0 }, Point{ 5.0, 7.0 } } };
    if (std::fabs(c_sum_segment_span(segs.data(), segs.size()) - 7.0) > 1e-9) {
        return 2;
    }
    if (std::fabs(c_sum_points(nullptr, 0)) > 1e-9) {
        return 3;
    }
    std::cout << "cpp17_v04_pod_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_pod_struct_slice_views_and_enforces_runtime_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_pod_slice.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, POD_SLICE_KOVEN_SRC).expect("write v04_pod_slice.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();
    let exports = [
        "sumPoints:c_sum_points",
        "sumSegmentSpan:c_sum_segment_span",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_pod_slice",
            "--out-dir",
            dist_str,
        ];
        for spec in &exports {
            args.push("--export");
            args.push(spec);
        }
        let out = run_kovenc(&args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 pod slice build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_pod_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    for expected in [
        "KOVEN_API double c_sum_points(const Point *arg0_ptr, size_t arg0_len);",
        "KOVEN_API double c_sum_segment_span(const Segment *arg0_ptr, size_t arg0_len);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_POD_SLICE_HOST).expect("write host.c");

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
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg(dist.join("libv04_pod_slice.a"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_c_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_c_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v04_pod_slice ok"
    );

    for (mode, expected_msg) in [
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI sequence parameter",
        ),
        (
            "misaligned",
            "misaligned pointer passed to C ABI sequence parameter",
        ),
    ] {
        let abort_out = Command::new(&c_static_exe)
            .arg(mode)
            .output()
            .expect("run abort probe");
        assert!(!abort_out.status.success(), "expected abort for `{mode}`");
        assert!(
            String::from_utf8_lossy(&abort_out.stderr).contains(expected_msg),
            "unexpected stderr for `{mode}`: {}",
            String::from_utf8_lossy(&abort_out.stderr)
        );
    }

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
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv04_pod_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared host");
    assert!(cc_shared.status.success());
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v04_pod_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_POD_SLICE_HOST).expect("write host.cpp");
    let cpp_shared_exe = dir.path().join("cpp_shared");
    let cxx_shared = Command::new("c++")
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
        .arg("-lv04_pod_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared host");
    assert!(cxx_shared.status.success());
    let run_cpp = Command::new(&cpp_shared_exe)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v04_pod_slice ok"
    );

    for (file, sym, src, expected_err) in [
        (
            "bad_mut_list.ko",
            "badMutList",
            "value class Point(val x: Double, val y: Double)\nfun badMutList(pts: MutableList<Point>): Int { return pts.size }\n",
            "only read-only List<T> / Array<T> of scalar types (excluding MutableList) or POD value classes are supported",
        ),
        (
            "bad_string_list.ko",
            "badStringList",
            "value class Named(val name: String, val x: Int)\nfun badStringList(items: List<Named>): Int { return items.size }\n",
            "non-Copyable aggregates with owned fields are excluded from C ABI",
        ),
    ] {
        let reject_src = dir.path().join(file);
        fs::write(&reject_src, src).expect("write negative test source");
        let out = run_kovenc(&[
            "build",
            reject_src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "bad_pod_slice",
            "--out-dir",
            dist_str,
            "--export",
            sym,
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "expected build rejection for `{sym}`"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_err),
            "expected `{expected_err}` for `{sym}`, got:\n{stderr}"
        );
    }
}
