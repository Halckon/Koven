//! End-to-end CLI tests for C ABI v0.3 read-only scalar sequence views (`List<T>` / `Array<T>`):
//! - Maps shared `List<T>` / `Array<T>` (numeric scalars) to `(const T *argN_ptr, size_t argN_len)`
//! - Zero-copy non-owning view with empty `(NULL, 0)` support, null+nonzero abort,
//!   alignment check abort, and rejection of `MutableList<T>`.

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
            "koven-c-lib-v03-slice-{prefix}-{}-{nanos}-{id}",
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

const V03_SLICE_LIB_SOURCE: &str = r#"
fun sumIntList(xs: List<Int>): Long {
    var acc: Long = 0L
    var i: Int = 0
    while (i < xs.size) {
        acc = acc + xs[i].toLong()
        i = i + 1
    }
    return acc
}

fun dotDoubleArray(a: Array<Double>, b: Array<Double>): Double {
    var n: Int = a.size
    if (b.size < n) {
        n = b.size
    }
    var acc: Double = 0.0
    var i: Int = 0
    while (i < n) {
        acc = acc + a[i] * b[i]
        i = i + 1
    }
    return acc
}

fun countUBytes(buf: List<UByte>, target: UByte): Int {
    var hits: Int = 0
    var i: Int = 0
    while (i < buf.size) {
        if (buf[i] == target) {
            hits = hits + 1
        }
        i = i + 1
    }
    return hits
}
"#;

const V03_SLICE_REJECT_SOURCE: &str = r#"
fun badMutList(xs: MutableList<Int>): Int {
    return xs.size
}
"#;

const C11_SLICE_HOST: &str = r#"
#include "v03_slice.h"
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int check_normal(void) {
    if (c_sum_int_list(NULL, 0) != 0) {
        fprintf(stderr, "FAIL empty null list\n");
        return 1;
    }
    int32_t nums[4] = {10, -3, 25, 8};
    if (c_sum_int_list(nums, 4) != 40) {
        fprintf(stderr, "FAIL sum_int_list\n");
        return 1;
    }

    double a[3] = {1.5, -2.0, 4.0};
    double b[3] = {2.0, 3.0, 0.5};
    double dot = c_dot_double_array(a, 3, b, 3);
    if (fabs(dot - (-1.0)) > 1e-12) {
        fprintf(stderr, "FAIL dot_double_array got=%f\n", dot);
        return 1;
    }
    if (fabs(c_dot_double_array(NULL, 0, b, 3)) > 1e-12) {
        fprintf(stderr, "FAIL dot empty\n");
        return 1;
    }

    uint8_t bytes[5] = {1u, 7u, 2u, 7u, 7u};
    if (c_count_ubytes(bytes, 5, 7u) != 3) {
        fprintf(stderr, "FAIL count_ubytes\n");
        return 1;
    }
    if (c_count_ubytes(NULL, 0, 7u) != 0) {
        fprintf(stderr, "FAIL count_ubytes empty\n");
        return 1;
    }

    printf("c11_v03_slice ok\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_nonzero") == 0) {
        (void)c_sum_int_list(NULL, 3);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "misaligned") == 0) {
        uint8_t raw[16];
        memset(raw, 0, sizeof(raw));
        const int32_t *unaligned = (const int32_t *)(raw + 1);
        (void)c_sum_int_list(unaligned, 2);
        return 0;
    }
    return check_normal();
}
"#;

const CPP17_SLICE_HOST: &str = r#"
#include "v03_slice.h"
#include <cmath>
#include <cstdint>
#include <iostream>
#include <vector>

int main() {
    std::vector<int32_t> xs = {100, 200, 300};
    if (c_sum_int_list(xs.data(), xs.size()) != 600) return 1;
    double a[2] = {3.0, 4.0};
    if (std::fabs(c_dot_double_array(a, 2, a, 2) - 25.0) > 1e-12) return 2;
    std::cout << "cpp17_v03_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v03_scalar_slice_views_and_enforces_runtime_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v03_slice.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, V03_SLICE_LIB_SOURCE).expect("write v03_slice.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();
    let exports = [
        "sumIntList:c_sum_int_list",
        "dotDoubleArray:c_dot_double_array",
        "countUBytes:c_count_ubytes",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v03_slice",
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
            "{kind} v0.3 slice build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v03_slice.h")).expect("read v03_slice.h");
    for expected in [
        "#include <stdint.h>",
        "#include <stddef.h>",
        "KOVEN_API int64_t c_sum_int_list(const int32_t *arg0_ptr, size_t arg0_len);",
        "KOVEN_API double c_dot_double_array(const double *arg0_ptr, size_t arg0_len, const double *arg1_ptr, size_t arg1_len);",
        "KOVEN_API int32_t c_count_ubytes(const uint8_t *arg0_ptr, size_t arg0_len, uint8_t arg1);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }
    assert!(!header.contains("<stdbool.h>"), "{header}");

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_SLICE_HOST).expect("write host.c");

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
        .arg(dist.join("libv03_slice.a"))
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
        "c11_v03_slice ok"
    );

    let null_nonzero = Command::new(&c_static_exe)
        .arg("null_nonzero")
        .output()
        .expect("run null_nonzero");
    assert!(!null_nonzero.status.success());
    assert!(
        String::from_utf8_lossy(&null_nonzero.stderr)
            .contains("null pointer passed with non-zero length to C ABI sequence parameter")
    );

    let misaligned = Command::new(&c_static_exe)
        .arg("misaligned")
        .output()
        .expect("run misaligned");
    assert!(!misaligned.status.success());
    assert!(
        String::from_utf8_lossy(&misaligned.stderr)
            .contains("misaligned pointer passed to C ABI sequence parameter")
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
        .arg("-lv03_slice")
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
        "c11_v03_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_SLICE_HOST).expect("write host.cpp");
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
        .arg("-lv03_slice")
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
        "cpp17_v03_slice ok"
    );

    // Reject MutableList<Int> cleanly at build time.
    let reject_src = dir.path().join("reject.ko");
    fs::write(&reject_src, V03_SLICE_REJECT_SOURCE).expect("write reject.ko");
    let reject_out = run_kovenc(&[
        "build",
        reject_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "bad_slice",
        "--out-dir",
        dist_str,
        "--export",
        "badMutList",
    ]);
    assert_ne!(reject_out.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&reject_out.stderr).contains("MutableList"),
        "{}",
        String::from_utf8_lossy(&reject_out.stderr)
    );
}
