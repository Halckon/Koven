//! End-to-end CLI tests for C ABI v0.4 nullable POD `value class` structs (`S?`):
//! - Maps `p: S?` -> `const S *argN` (`NULL` = `null`)
//! - Maps return `S?` -> `bool fn(..., S *out_val)` (`true` = present and written,
//!   `false` = `null` leaving `*out_val` untouched; `out_val == NULL` aborts)
//! - Verifies C11 static/shared and C++17 shared host consumption plus compile-time
//!   rejection of `inout S?` and nullable non-numeric POD (`Flagged?`).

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
            "koven-c-lib-v04-nullable-pod-{prefix}-{}-{nanos}-{id}",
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

const NULLABLE_POD_KOVEN_SRC: &str = r#"
value class Point(val x: Double, val y: Double)

fun shiftOpt(p: Point?, dx: Double, dy: Double): Point? {
    if (p == null) {
        return null
    }
    return Point(p.x + dx, p.y + dy)
}
"#;

const C11_NULLABLE_POD_HOST: &str = r#"
#include "v04_nullable_pod.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

static int approx(double a, double b) {
    return fabs(a - b) < 1e-9;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_out") == 0) {
        (void)c_shift_opt(NULL, 1.0, 2.0, NULL);
        return 0;
    }

    Point sentinel = { 99.0, -99.0 };
    Point out = sentinel;
    bool present = c_shift_opt(NULL, 1.0, 2.0, &out);
    if (present) {
        fprintf(stderr, "expected false for NULL input\n");
        return 1;
    }
    if (!approx(out.x, sentinel.x) || !approx(out.y, sentinel.y)) {
        fprintf(stderr, "out_val was mutated on null return\n");
        return 2;
    }

    Point in = { 3.0, 4.0 };
    present = c_shift_opt(&in, 2.5, -1.5, &out);
    if (!present) {
        fprintf(stderr, "expected true for non-NULL input\n");
        return 3;
    }
    if (!approx(out.x, 5.5) || !approx(out.y, 2.5)) {
        fprintf(stderr, "shift_opt mismatch: (%f, %f)\n", out.x, out.y);
        return 4;
    }

    printf("c11_v04_nullable_pod ok\n");
    return 0;
}
"#;

const CPP17_NULLABLE_POD_HOST: &str = r#"
#include "v04_nullable_pod.h"
#include <cmath>
#include <iostream>

int main() {
    Point out{7.0, 8.0};
    if (c_shift_opt(nullptr, 1.0, 2.0, &out)) {
        return 1;
    }
    Point in{1.0, 2.0};
    if (!c_shift_opt(&in, 3.0, 4.0, &out)) {
        return 2;
    }
    if (std::fabs(out.x - 4.0) > 1e-9 || std::fabs(out.y - 6.0) > 1e-9) {
        return 3;
    }
    std::cout << "cpp17_v04_nullable_pod ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_nullable_pod_structs_and_enforces_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_nullable_pod.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, NULLABLE_POD_KOVEN_SRC).expect("write v04_nullable_pod.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_nullable_pod",
            "--out-dir",
            dist_str,
            "--export",
            "shiftOpt:c_shift_opt",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 nullable pod build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_nullable_pod.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API bool c_shift_opt(const Point *arg0, double arg1, double arg2, Point *out_val);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_NULLABLE_POD_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_nullable_pod.a"))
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
        "c11_v04_nullable_pod ok"
    );

    let abort_out = Command::new(&c_static_exe)
        .arg("null_out")
        .output()
        .expect("run null_out probe");
    assert!(!abort_out.status.success(), "expected abort for null_out");
    assert!(
        String::from_utf8_lossy(&abort_out.stderr)
            .contains("null out_val pointer passed to C ABI nullable scalar return"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&abort_out.stderr)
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
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv04_nullable_pod")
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
        "c11_v04_nullable_pod ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_NULLABLE_POD_HOST).expect("write host.cpp");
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
        .arg("-lv04_nullable_pod")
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
        "cpp17_v04_nullable_pod ok"
    );

    for (file, sym, src, expected_err) in [
        (
            "bad_inout_opt.ko",
            "badInOutOpt",
            "value class Point(val x: Double, val y: Double)\nfun badInOutOpt(inout p: Point?) { p = null }\n",
            "inout nullable POD struct parameters are excluded from C ABI",
        ),
        (
            "bad_opt_string.ko",
            "badOptString",
            "value class Named(val name: String, val x: Int)\nfun badOptString(f: Named?): Int { if (f == null) { return 0 }; return f.x }\n",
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
            "bad_nullable_pod",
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
