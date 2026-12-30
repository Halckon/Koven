//! End-to-end CLI tests for C ABI v0.2 `inout` scalar pointer bridge (`T *`)
//! and runtime null-pointer boundary enforcement across C11 and C++17 hosts.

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
            "koven-c-lib-v02-inout-{prefix}-{}-{nanos}-{id}",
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

const V02_INOUT_LIB_SOURCE: &str = r#"
fun flipFlag(inout flag: Boolean): Boolean {
    flag = !flag
    return flag
}

fun setByte(inout dst: Byte, value: Byte): Unit {
    dst = value
}

fun setUByte(inout dst: UByte, value: UByte): Unit {
    dst = value
}

fun setShort(inout dst: Short, value: Short): Unit {
    dst = value
}

fun setUShort(inout dst: UShort, value: UShort): Unit {
    dst = value
}

fun addAssignInt(inout acc: Int, delta: Int): Int {
    acc = acc + delta
    return acc
}

fun setUInt(inout dst: UInt, value: UInt): Unit {
    dst = value
}

fun addAssignLong(inout acc: Long, delta: Long): Long {
    acc = acc + delta
    return acc
}

fun setULong(inout dst: ULong, value: ULong): Unit {
    dst = value
}

fun scaleFloat(inout value: Float, factor: Float): Float {
    value = value * factor
    return value
}

fun accumulateDouble(inout sum: Double, delta: Double): Double {
    sum = sum + delta
    return sum
}

fun swapInts(inout a: Int, inout b: Int): Unit {
    val tmp = a
    a = b
    b = tmp
}

fun aliasSplitInts(inout a: Int, inout b: Int): Int {
    a = a + 10
    val observedB = b
    b = b + 100
    return observedB
}

fun aliasFlipBools(inout a: Boolean, inout b: Boolean): Boolean {
    a = !a
    val observedB = b
    b = false
    return observedB
}
"#;

const C11_INOUT_HOST: &str = r#"
#include "v02_inout.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int check_normal(void) {
    bool flag = false;
    if (!v02_flip_flag(&flag) || flag != true) {
        fprintf(stderr, "FAIL flip false->true\n");
        return 1;
    }
    if (v02_flip_flag(&flag) || flag != false) {
        fprintf(stderr, "FAIL flip true->false\n");
        return 1;
    }

    int8_t b = 1;
    v02_set_byte(&b, -120);
    if (b != -120) { fprintf(stderr, "FAIL byte\n"); return 1; }

    uint8_t ub = 1u;
    v02_set_ubyte(&ub, 250u);
    if (ub != 250u) { fprintf(stderr, "FAIL ubyte\n"); return 1; }

    int16_t s = 1;
    v02_set_short(&s, -30000);
    if (s != -30000) { fprintf(stderr, "FAIL short\n"); return 1; }

    uint16_t us = 1u;
    v02_set_ushort(&us, 65000u);
    if (us != 65000u) { fprintf(stderr, "FAIL ushort\n"); return 1; }

    int32_t acc = 10;
    int32_t ret = v02_add_assign_int(&acc, 32);
    if (acc != 42 || ret != 42) { fprintf(stderr, "FAIL int\n"); return 1; }

    uint32_t ui = 0u;
    v02_set_uint(&ui, 4000000000u);
    if (ui != 4000000000u) { fprintf(stderr, "FAIL uint\n"); return 1; }

    int64_t lacc = 100000000000LL;
    int64_t lret = v02_add_assign_long(&lacc, -25000000000LL);
    if (lacc != 75000000000LL || lret != 75000000000LL) {
        fprintf(stderr, "FAIL long\n");
        return 1;
    }

    uint64_t ul = 0ULL;
    v02_set_ulong(&ul, 18000000000000000000ULL);
    if (ul != 18000000000000000000ULL) { fprintf(stderr, "FAIL ulong\n"); return 1; }

    float fv = 1.5f;
    float fret = v02_scale_float(&fv, -2.0f);
    if (fabsf(fv - (-3.0f)) > 1e-6f || fabsf(fret - (-3.0f)) > 1e-6f) {
        fprintf(stderr, "FAIL float\n");
        return 1;
    }

    double dv = 10.25;
    double dret = v02_accumulate_double(&dv, 0.5);
    if (fabs(dv - 10.75) > 1e-12 || fabs(dret - 10.75) > 1e-12) {
        fprintf(stderr, "FAIL double\n");
        return 1;
    }

    int32_t x = 7;
    int32_t y = 99;
    v02_swap_ints(&x, &y);
    if (x != 99 || y != 7) { fprintf(stderr, "FAIL swap\n"); return 1; }

    /* Aliased inout pointers: isolated entry slots preserve exclusive borrows;
       left-to-right writeback makes the second parameter's final value win. */
    int32_t aliased = 5;
    int32_t seen_b = v02_alias_split_ints(&aliased, &aliased);
    if (seen_b != 5 || aliased != 105) {
        fprintf(stderr, "FAIL aliased int seen_b=%d aliased=%d\n", seen_b, aliased);
        return 1;
    }

    /* Aliased Boolean pointers + non-canonical byte normalization (2 -> true, writeback 0/1). */
    uint8_t raw_bool = 2u;
    bool seen_bool = v02_alias_flip_bools((bool *)&raw_bool, (bool *)&raw_bool);
    if (!seen_bool || raw_bool != 0u) {
        fprintf(stderr, "FAIL aliased bool seen=%d raw=%u\n", (int)seen_bool, (unsigned)raw_bool);
        return 1;
    }
    uint8_t raw_flip = 4u;
    bool flipped = v02_flip_flag((bool *)&raw_flip);
    if (flipped || raw_flip != 0u) {
        fprintf(stderr, "FAIL non-canonical bool flip=%d raw=%u\n", (int)flipped, (unsigned)raw_flip);
        return 1;
    }

    printf("c11_v02_inout ok\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_first") == 0) {
        (void)v02_add_assign_int(NULL, 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_second") == 0) {
        int32_t x = 5;
        v02_swap_ints(&x, NULL);
        return 0;
    }
    return check_normal();
}
"#;

const CPP17_INOUT_HOST: &str = r#"
#include "v02_inout.h"
#include <cmath>
#include <cstdint>
#include <iostream>

int main() {
    bool flag = true;
    if (v02_flip_flag(&flag) || flag) return 1;

    int32_t a = -5;
    int32_t b = 17;
    v02_swap_ints(&a, &b);
    if (a != 17 || b != -5) return 2;

    double sum = 1.25;
    if (std::fabs(v02_accumulate_double(&sum, 2.75) - 4.0) > 1e-12 || std::fabs(sum - 4.0) > 1e-12) {
        return 3;
    }

    std::cout << "cpp17_v02_inout ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v02_inout_scalar_pointer_bridge_and_enforces_null_abort() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v02_inout.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, V02_INOUT_LIB_SOURCE).expect("write v02_inout.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let exports = [
        "flipFlag:v02_flip_flag",
        "setByte:v02_set_byte",
        "setUByte:v02_set_ubyte",
        "setShort:v02_set_short",
        "setUShort:v02_set_ushort",
        "addAssignInt:v02_add_assign_int",
        "setUInt:v02_set_uint",
        "addAssignLong:v02_add_assign_long",
        "setULong:v02_set_ulong",
        "scaleFloat:v02_scale_float",
        "accumulateDouble:v02_accumulate_double",
        "swapInts:v02_swap_ints",
        "aliasSplitInts:v02_alias_split_ints",
        "aliasFlipBools:v02_alias_flip_bools",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v02_inout",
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
            "{kind} v0.2 inout build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v02_inout.h")).expect("read v02_inout.h");
    for expected in [
        "#include <stdint.h>",
        "#include <stdbool.h>",
        "KOVEN_API bool v02_flip_flag(bool *arg0);",
        "KOVEN_API void v02_set_byte(int8_t *arg0, int8_t arg1);",
        "KOVEN_API void v02_set_ubyte(uint8_t *arg0, uint8_t arg1);",
        "KOVEN_API void v02_set_short(int16_t *arg0, int16_t arg1);",
        "KOVEN_API void v02_set_ushort(uint16_t *arg0, uint16_t arg1);",
        "KOVEN_API int32_t v02_add_assign_int(int32_t *arg0, int32_t arg1);",
        "KOVEN_API void v02_set_uint(uint32_t *arg0, uint32_t arg1);",
        "KOVEN_API int64_t v02_add_assign_long(int64_t *arg0, int64_t arg1);",
        "KOVEN_API void v02_set_ulong(uint64_t *arg0, uint64_t arg1);",
        "KOVEN_API float v02_scale_float(float *arg0, float arg1);",
        "KOVEN_API double v02_accumulate_double(double *arg0, double arg1);",
        "KOVEN_API void v02_swap_ints(int32_t *arg0, int32_t *arg1);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_INOUT_HOST).expect("write host.c");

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
        .arg(dist.join("libv02_inout.a"))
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
        "c11_v02_inout ok"
    );

    // Runtime null-pointer boundary check: both first and second inout params must abort deterministically.
    for mode in ["null_first", "null_second"] {
        let null_run = Command::new(&c_static_exe)
            .arg(mode)
            .output()
            .expect("run null check");
        assert!(
            !null_run.status.success(),
            "expected abort for {mode}, but process exited with {:?}",
            null_run.status
        );
        let stderr = String::from_utf8_lossy(&null_run.stderr);
        assert!(
            stderr.contains("null pointer passed to C ABI inout parameter"),
            "missing null-pointer diagnostic for {mode}, stderr:\n{stderr}"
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
        .arg("-lv02_inout")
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
        "c11_v02_inout ok"
    );

    let shared_null = Command::new(&c_shared_exe)
        .arg("null_first")
        .output()
        .expect("run shared null check");
    assert!(!shared_null.status.success());
    assert!(
        String::from_utf8_lossy(&shared_null.stderr)
            .contains("null pointer passed to C ABI inout parameter")
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_INOUT_HOST).expect("write host.cpp");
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
        .arg("-lv02_inout")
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
        "cpp17_v02_inout ok"
    );
}

#[test]
fn cli_still_rejects_non_scalar_inout_parameters() {
    let dir = TempDir::create("reject-non-scalar");
    let source = dir.path().join("reject_inout.ko");
    let dist = dir.path().join("dist");
    fs::write(
        &source,
        "fun badStr(inout s: String): Unit { s = \"x\" }\nfun badChar(inout c: Char): Unit { c = 'a' }\n",
    )
    .expect("write reject_inout.ko");

    for spec in ["badStr:c_bad_str", "badChar:c_bad_char"] {
        let out = run_kovenc(&[
            "build",
            source.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "bad_inout",
            "--export",
            spec,
            "--out-dir",
            dist.to_str().unwrap(),
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "expected failure for {spec}, but succeeded"
        );
    }
}
