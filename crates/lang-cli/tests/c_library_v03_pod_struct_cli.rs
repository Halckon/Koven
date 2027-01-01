//! End-to-end CLI tests for C ABI v0.3 pure-numeric `Copyable` POD `value class` structs:
//! - Emits `typedef struct { ... } Name;` in topological dependency order (`Point` before `Segment`)
//! - Maps `p: S` -> `const S *argN`, `inout p: S` -> `S *argN` (with aliasing isolation),
//!   and return `S` -> `void fn(..., S *out_val)`
//! - Verifies C11 static/shared and C++17 shared host consumption, `NULL` pointer aborts,
//!   and compile-time rejection of non-numeric `value class` (`String`).
//!   Note: in C ABI v0.5, non-generic heap `class` types (`HeapBox`) are accepted as opaque resource handles.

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
            "koven-c-lib-v03-pod-{prefix}-{}-{nanos}-{id}",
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

const POD_STRUCT_KOVEN_SRC: &str = r#"
value class Point(val x: Double, val y: Double)

value class Segment(val a: Point, val b: Point)

fun dot(p: Point, q: Point): Double {
    return p.x * q.x + p.y * q.y
}

fun midpoint(seg: Segment): Point {
    return Point((seg.a.x + seg.b.x) * 0.5, (seg.a.y + seg.b.y) * 0.5)
}

fun translate(inout p: Point, dx: Double, dy: Double) {
    p = Point(p.x + dx, p.y + dy)
}

fun aliasUpdate(inout a: Point, inout b: Point) {
    a = Point(a.x + 10.0, a.y + 1.0)
    b = Point(b.x + 20.0, b.y + 2.0)
}
"#;

const POD_REJECT_SRC: &str = r#"
value class Named(val name: String, val x: Int)
class HeapBox(val x: Int)

fun badString(f: Named): Int {
    return f.x
}

fun badHeap(b: HeapBox): Int {
    return b.x
}
"#;

const C11_POD_HOST: &str = r#"
#include "v03_pod.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int approx(double a, double b) {
    return fabs(a - b) < 1e-9;
}

int main(int argc, char **argv) {
    if (argc == 2) {
        Point p = { 1.0, 2.0 };
        if (strcmp(argv[1], "null_in") == 0) {
            (void)c_dot(NULL, &p);
            return 0;
        }
        if (strcmp(argv[1], "null_inout") == 0) {
            c_translate(NULL, 1.0, 2.0);
            return 0;
        }
        if (strcmp(argv[1], "null_out") == 0) {
            Segment s = { { 0.0, 0.0 }, { 2.0, 4.0 } };
            c_midpoint(&s, NULL);
            return 0;
        }
    }

    Point p = { 3.0, 4.0 };
    Point q = { 2.0, -1.0 };
    double d = c_dot(&p, &q);
    if (!approx(d, 2.0)) {
        fprintf(stderr, "dot mismatch: %f\n", d);
        return 1;
    }

    Segment seg = { { 1.0, 2.0 }, { 5.0, 10.0 } };
    Point mid = { 0.0, 0.0 };
    c_midpoint(&seg, &mid);
    if (!approx(mid.x, 3.0) || !approx(mid.y, 6.0)) {
        fprintf(stderr, "midpoint mismatch: (%f, %f)\n", mid.x, mid.y);
        return 2;
    }

    Point moved = { 1.5, -2.5 };
    c_translate(&moved, 2.5, 4.5);
    if (!approx(moved.x, 4.0) || !approx(moved.y, 2.0)) {
        fprintf(stderr, "translate mismatch: (%f, %f)\n", moved.x, moved.y);
        return 3;
    }

    // Same-address aliasing isolation: both inout parameters observe original {5, 6};
    // left-to-right writeback means b's result {25, 8} wins.
    Point aliased = { 5.0, 6.0 };
    c_alias_update(&aliased, &aliased);
    if (!approx(aliased.x, 25.0) || !approx(aliased.y, 8.0)) {
        fprintf(stderr, "alias_update mismatch: (%f, %f)\n", aliased.x, aliased.y);
        return 4;
    }

    printf("c11_v03_pod ok\n");
    return 0;
}
"#;

const CPP17_POD_HOST: &str = r#"
#include "v03_pod.h"
#include <cmath>
#include <iostream>

int main() {
    Point a{1.0, 3.0};
    Point b{5.0, 7.0};
    Segment s{a, b};
    Point mid{0.0, 0.0};
    c_midpoint(&s, &mid);
    if (std::fabs(mid.x - 3.0) > 1e-9 || std::fabs(mid.y - 5.0) > 1e-9) {
        return 1;
    }
    c_translate(&mid, -1.0, 2.0);
    if (std::fabs(mid.x - 2.0) > 1e-9 || std::fabs(mid.y - 7.0) > 1e-9) {
        return 2;
    }
    std::cout << "cpp17_v03_pod ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v03_pod_structs_and_enforces_null_and_type_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v03_pod.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, POD_STRUCT_KOVEN_SRC).expect("write v03_pod.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();
    let exports = [
        "dot:c_dot",
        "midpoint:c_midpoint",
        "translate:c_translate",
        "aliasUpdate:c_alias_update",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v03_pod",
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
            "{kind} v0.3 pod build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v03_pod.h")).expect("read v03_pod.h");
    let point_pos = header
        .find("typedef struct {\n    double x;\n    double y;\n} Point;")
        .unwrap_or_else(|| panic!("missing Point typedef in header:\n{header}"));
    let seg_pos = header
        .find("typedef struct {\n    Point a;\n    Point b;\n} Segment;")
        .unwrap_or_else(|| panic!("missing Segment typedef in header:\n{header}"));
    assert!(
        point_pos < seg_pos,
        "Point must be emitted before Segment:\n{header}"
    );
    for expected in [
        "KOVEN_API double c_dot(const Point *arg0, const Point *arg1);",
        "KOVEN_API void c_midpoint(const Segment *arg0, Point *out_val);",
        "KOVEN_API void c_translate(Point *arg0, double arg1, double arg2);",
        "KOVEN_API void c_alias_update(Point *arg0, Point *arg1);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_POD_HOST).expect("write host.c");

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
        .arg(dist.join("libv03_pod.a"))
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
        "c11_v03_pod ok"
    );

    for (mode, expected_msg) in [
        ("null_in", "null pointer passed to C ABI struct parameter"),
        (
            "null_inout",
            "null pointer passed to C ABI inout struct parameter",
        ),
        (
            "null_out",
            "null out_val pointer passed to C ABI struct return",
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
        .arg("-lv03_pod")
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
        "c11_v03_pod ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_POD_HOST).expect("write host.cpp");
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
        .arg("-lv03_pod")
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
        "cpp17_v03_pod ok"
    );

    let reject_src = dir.path().join("reject.ko");
    fs::write(&reject_src, POD_REJECT_SRC).expect("write reject.ko");
    let bad_string_out = run_kovenc(&[
        "build",
        reject_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "bad_pod",
        "--out-dir",
        dist_str,
        "--export",
        "badString",
    ]);
    assert_ne!(
        bad_string_out.status.code(),
        Some(0),
        "expected build rejection for `badString`"
    );

    // C ABI v0.5 promotes non-generic heap `class` types to opaque resource handles.
    let handle_out = run_kovenc(&[
        "build",
        reject_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "heap_handle",
        "--out-dir",
        dist_str,
        "--export",
        "badHeap",
    ]);
    assert_eq!(
        handle_out.status.code(),
        Some(0),
        "expected v0.5 opaque handle acceptance for `badHeap`:\n{}",
        String::from_utf8_lossy(&handle_out.stderr)
    );
    let handle_header =
        fs::read_to_string(dist.join("heap_handle.h")).expect("read heap_handle.h");
    assert!(
        handle_header.contains("typedef struct Koven_HeapBox Koven_HeapBox;")
            && handle_header.contains("const Koven_HeapBox *arg0"),
        "expected opaque handle declaration for HeapBox in header:\n{handle_header}"
    );
}
