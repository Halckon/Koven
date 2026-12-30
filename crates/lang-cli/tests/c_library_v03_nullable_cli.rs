//! End-to-end CLI tests for C ABI v0.3 nullable scalar (`T?`) bridge:
//! - Parameter `x: T?` -> `const T *argN` (`NULL` = `null`)
//! - Return `T?` -> `bool fn(..., T *out_val)` (`out_val == NULL` aborts)
//! - Covers `Int?`, `Boolean?`, `Double?`, `Char?`, `Byte?`, `ULong?`,
//!   non-canonical `bool` normalization, invalid `Char` abort, and C11/C++17 hosts.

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
            "koven-c-lib-v03-nullable-{prefix}-{}-{nanos}-{id}",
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

const V03_NULLABLE_LIB_SOURCE: &str = r#"
fun unwrapOrInt(x: Int?, fallback: Int): Int {
    return x ?: fallback
}

fun safeDiv(a: Int, b: Int): Int? {
    if (b == 0) {
        return null
    }
    return a / b
}

fun invertOptBool(flag: Boolean?): Boolean? {
    if (flag == null) {
        return null
    }
    return !flag
}

fun scaleOptDouble(value: Double?, factor: Double): Double? {
    if (value == null) {
        return null
    }
    return value * factor
}

fun echoOptChar(c: Char?): Char? {
    return c
}

fun optCharToCode(c: Char?): Int {
    if (c == null) {
        return -1
    }
    return c.code
}

fun bumpOptByte(b: Byte?): Byte? {
    if (b == null) {
        return null
    }
    return b
}

fun echoOptULong(v: ULong?): ULong? {
    return v
}
"#;

const C11_NULLABLE_HOST: &str = r#"
#include "v03_nullable.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int check_normal(void) {
    int32_t v = 42;
    if (c_unwrap_or_int(NULL, -7) != -7) { fprintf(stderr, "FAIL unwrap null\n"); return 1; }
    if (c_unwrap_or_int(&v, -7) != 42) { fprintf(stderr, "FAIL unwrap some\n"); return 1; }

    int32_t out_i = 999;
    if (c_safe_div(10, 0, &out_i) != false || out_i != 999) {
        fprintf(stderr, "FAIL safe_div null out_i=%d\n", out_i);
        return 1;
    }
    if (c_safe_div(42, 6, &out_i) != true || out_i != 7) {
        fprintf(stderr, "FAIL safe_div some out_i=%d\n", out_i);
        return 1;
    }

    uint8_t out_b_raw = 0xAAu;
    if (c_invert_opt_bool(NULL, (bool *)&out_b_raw) != false || out_b_raw != 0xAAu) {
        fprintf(stderr, "FAIL invert_bool null\n");
        return 1;
    }
    uint8_t non_canon_true = 3u;
    if (c_invert_opt_bool((const bool *)&non_canon_true, (bool *)&out_b_raw) != true || out_b_raw != 0u) {
        fprintf(stderr, "FAIL invert_bool non-canon raw=%u\n", (unsigned)out_b_raw);
        return 1;
    }
    bool false_val = false;
    if (c_invert_opt_bool(&false_val, (bool *)&out_b_raw) != true || out_b_raw != 1u) {
        fprintf(stderr, "FAIL invert_bool false raw=%u\n", (unsigned)out_b_raw);
        return 1;
    }

    double out_d = -1.0;
    if (c_scale_opt_double(NULL, 2.5, &out_d) != false || fabs(out_d - (-1.0)) > 1e-12) {
        fprintf(stderr, "FAIL scale_double null\n");
        return 1;
    }
    double d_in = 3.5;
    if (c_scale_opt_double(&d_in, 2.0, &out_d) != true || fabs(out_d - 7.0) > 1e-12) {
        fprintf(stderr, "FAIL scale_double some\n");
        return 1;
    }

    uint32_t out_c = 0x41u;
    if (c_echo_opt_char(NULL, &out_c) != false || out_c != 0x41u) {
        fprintf(stderr, "FAIL echo_char null\n");
        return 1;
    }
    uint32_t emoji = 0x1F600u;
    if (c_echo_opt_char(&emoji, &out_c) != true || out_c != 0x1F600u) {
        fprintf(stderr, "FAIL echo_char some\n");
        return 1;
    }
    if (c_opt_char_to_code(NULL) != -1 || c_opt_char_to_code(&emoji) != 0x1F600) {
        fprintf(stderr, "FAIL opt_char_to_code\n");
        return 1;
    }

    int8_t b_in = -120;
    int8_t out_b = 0;
    if (c_bump_opt_byte(&b_in, &out_b) != true || out_b != -120) {
        fprintf(stderr, "FAIL opt_byte\n");
        return 1;
    }

    uint64_t ul_in = 18000000000000000000ULL;
    uint64_t out_ul = 0ULL;
    if (c_echo_opt_ulong(&ul_in, &out_ul) != true || out_ul != ul_in) {
        fprintf(stderr, "FAIL opt_ulong\n");
        return 1;
    }

    printf("c11_v03_nullable ok\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_out_val") == 0) {
        (void)c_safe_div(10, 2, NULL);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "bad_opt_char") == 0) {
        uint32_t surrogate = 0xD800u;
        (void)c_opt_char_to_code(&surrogate);
        return 0;
    }
    return check_normal();
}
"#;

const CPP17_NULLABLE_HOST: &str = r#"
#include "v03_nullable.h"
#include <cmath>
#include <cstdint>
#include <iostream>

int main() {
    int32_t q = 0;
    if (!c_safe_div(100, 4, &q) || q != 25) return 1;
    if (c_safe_div(100, 0, &q)) return 2;

    uint32_t c = 0x4E2Du;
    uint32_t out_c = 0;
    if (!c_echo_opt_char(&c, &out_c) || out_c != 0x4E2Du) return 3;

    double d = 1.5;
    double out_d = 0.0;
    if (!c_scale_opt_double(&d, 4.0, &out_d) || std::fabs(out_d - 6.0) > 1e-12) return 4;

    std::cout << "cpp17_v03_nullable ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v03_nullable_scalars_and_enforces_runtime_aborts() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v03_nullable.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, V03_NULLABLE_LIB_SOURCE).expect("write v03_nullable.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let exports = [
        "unwrapOrInt:c_unwrap_or_int",
        "safeDiv:c_safe_div",
        "invertOptBool:c_invert_opt_bool",
        "scaleOptDouble:c_scale_opt_double",
        "echoOptChar:c_echo_opt_char",
        "optCharToCode:c_opt_char_to_code",
        "bumpOptByte:c_bump_opt_byte",
        "echoOptULong:c_echo_opt_ulong",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v03_nullable",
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
            "{kind} v0.3 nullable build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v03_nullable.h")).expect("read v03_nullable.h");
    for expected in [
        "#include <stdint.h>",
        "#include <stdbool.h>",
        "KOVEN_API int32_t c_unwrap_or_int(const int32_t *arg0, int32_t arg1);",
        "KOVEN_API bool c_safe_div(int32_t arg0, int32_t arg1, int32_t *out_val);",
        "KOVEN_API bool c_invert_opt_bool(const bool *arg0, bool *out_val);",
        "KOVEN_API bool c_scale_opt_double(const double *arg0, double arg1, double *out_val);",
        "KOVEN_API bool c_echo_opt_char(const uint32_t *arg0, uint32_t *out_val);",
        "KOVEN_API int32_t c_opt_char_to_code(const uint32_t *arg0);",
        "KOVEN_API bool c_bump_opt_byte(const int8_t *arg0, int8_t *out_val);",
        "KOVEN_API bool c_echo_opt_ulong(const uint64_t *arg0, uint64_t *out_val);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_NULLABLE_HOST).expect("write host.c");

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
        .arg(dist.join("libv03_nullable.a"))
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
    assert_eq!(
        run_c_static.status.code(),
        Some(0),
        "C11 static runtime failed:\n{}",
        String::from_utf8_lossy(&run_c_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v03_nullable ok"
    );

    // Runtime aborts: NULL out_val and invalid Unicode scalar behind non-null Char? pointer.
    let null_out = Command::new(&c_static_exe)
        .arg("null_out_val")
        .output()
        .expect("run null_out_val");
    assert!(!null_out.status.success());
    assert!(
        String::from_utf8_lossy(&null_out.stderr)
            .contains("null out_val pointer passed to C ABI nullable scalar return")
    );

    let bad_char = Command::new(&c_static_exe)
        .arg("bad_opt_char")
        .output()
        .expect("run bad_opt_char");
    assert!(!bad_char.status.success());
    assert!(
        String::from_utf8_lossy(&bad_char.stderr)
            .contains("invalid Unicode scalar value passed to C ABI Char parameter")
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
        .arg("-lv03_nullable")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc_shared.status.success(),
        "C11 shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(
        run_c_shared.status.code(),
        Some(0),
        "C11 shared runtime failed:\n{}",
        String::from_utf8_lossy(&run_c_shared.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v03_nullable ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_NULLABLE_HOST).expect("write host.cpp");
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
        .arg("-lv03_nullable")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared host");
    assert!(
        cxx_shared.status.success(),
        "C++17 shared link failed:\n{}",
        String::from_utf8_lossy(&cxx_shared.stderr)
    );
    let run_cpp = Command::new(&cpp_shared_exe)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v03_nullable ok"
    );
}
