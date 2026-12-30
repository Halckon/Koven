//! End-to-end CLI tests for C ABI v0.2 scalar surface expansion:
//! `Boolean` (`bool` via `<stdbool.h>`), `Float` (`float`), and `Double` (`double`).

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
            "koven-c-lib-v02-scalars-{prefix}-{}-{nanos}-{id}",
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

const SCALARS_SOURCE: &str = r#"
fun invertBool(flag: Boolean): Boolean = !flag

fun xorBool(a: Boolean, b: Boolean): Boolean = a != b

fun selectDouble(flag: Boolean, whenTrue: Double, whenFalse: Double): Double {
    if (flag) {
        return whenTrue
    } else {
        return whenFalse
    }
}

fun addFloat(a: Float, b: Float): Float = a + b

fun identityFloat(x: Float): Float = x

fun addDouble(a: Double, b: Double): Double = a + b

fun identityDouble(x: Double): Double = x

fun isGreaterDouble(a: Double, b: Double): Boolean = a > b

fun spillFloats(
    a0: Float,
    a1: Float,
    a2: Float,
    a3: Float,
    a4: Float,
    a5: Float,
    a6: Float,
    a7: Float,
    a8: Float,
    a9: Float
): Float = a0 + a9

fun mixedRegisterSpill(
    i0: Int,
    b0: Boolean,
    f0: Float,
    d0: Double,
    i1: Int,
    b1: Boolean,
    f1: Float,
    d1: Double,
    d2: Double,
    d3: Double,
    d4: Double,
    d5: Double,
    d6: Double,
    d7: Double,
    d8: Double
): Double {
    if (b0 && !b1) {
        return d0 + d8
    } else {
        return d1 + d7
    }
}
"#;

const C11_SCALARS_HOST: &str = r#"
#include "v02_scalars.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define CHECK(cond, msg) \
    do { if (!(cond)) { fprintf(stderr, "FAIL C11: %s\n", (msg)); exit(1); } } while (0)

int main(void) {
    CHECK(kv_invert(true) == false, "kv_invert(true)");
    CHECK(kv_invert(false) == true, "kv_invert(false)");
    CHECK(kv_xor(true, false) == true, "kv_xor(true, false)");
    CHECK(kv_xor(true, true) == false, "kv_xor(true, true)");
    CHECK(kv_xor(false, false) == false, "kv_xor(false, false)");

    CHECK(kv_select(true, 1.5, -2.5) == 1.5, "kv_select(true)");
    CHECK(kv_select(false, 1.5, -2.5) == -2.5, "kv_select(false)");

    CHECK(kv_add_f(1.25f, 2.5f) == 3.75f, "kv_add_f");
    CHECK(kv_add_d(-10.5, 4.25) == -6.25, "kv_add_d");

    /* IEEE 754 edge cases: -0.0 sign bit, NaN, +Inf, -Inf */
    float neg_zero_f = kv_id_f(-0.0f);
    CHECK(neg_zero_f == 0.0f && signbit(neg_zero_f) != 0, "float -0.0 signbit");
    float pos_zero_f = kv_id_f(0.0f);
    CHECK(pos_zero_f == 0.0f && signbit(pos_zero_f) == 0, "float +0.0 signbit");
    CHECK(isnan(kv_id_f(NAN)), "float NaN");
    CHECK(isinf(kv_id_f(INFINITY)) && signbit(kv_id_f(INFINITY)) == 0, "float +Inf");
    CHECK(isinf(kv_id_f(-INFINITY)) && signbit(kv_id_f(-INFINITY)) != 0, "float -Inf");

    double neg_zero_d = kv_id_d(-0.0);
    CHECK(neg_zero_d == 0.0 && signbit(neg_zero_d) != 0, "double -0.0 signbit");
    CHECK(isnan(kv_id_d((double)NAN)), "double NaN");
    CHECK(isinf(kv_id_d((double)INFINITY)) && signbit(kv_id_d((double)INFINITY)) == 0, "double +Inf");
    CHECK(isinf(kv_id_d(-(double)INFINITY)) && signbit(kv_id_d(-(double)INFINITY)) != 0, "double -Inf");

    CHECK(kv_gt_d(3.5, 2.5) == true, "kv_gt_d true");
    CHECK(kv_gt_d(2.5, 3.5) == false, "kv_gt_d false");
    CHECK(kv_gt_d((double)NAN, 1.0) == false, "kv_gt_d NaN");

    /* 10 float arguments: spills past v0-v7 (AAPCS64) and xmm0-xmm7 (SysV AMD64) */
    CHECK(kv_spill_f(1.5f, 2.0f, 3.0f, 4.0f, 5.0f, 6.0f, 7.0f, 8.0f, 9.0f, 10.25f) == 11.75f,
          "kv_spill_f");

    /* Mixed int + bool + float + double register/stack spilling */
    CHECK(kv_mixed(1, true, 0.5f, 10.0, 2, false, 1.5f, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.5) == 100.5,
          "kv_mixed branch true");
    CHECK(kv_mixed(1, true, 0.5f, 10.0, 2, true, 1.5f, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.25, 90.5) == 100.25,
          "kv_mixed branch false");

    printf("c11_v02_scalars ok\n");
    return 0;
}
"#;

const CPP17_SCALARS_HOST: &str = r#"
#include "v02_scalars.h"
#include <cmath>
#include <iostream>
#include <limits>

int main() {
    if (kv_invert(true) != false || kv_invert(false) != true) return 1;
    if (kv_xor(true, false) != true || kv_xor(false, false) != false) return 2;
    if (kv_add_f(0.5f, 0.25f) != 0.75f) return 3;
    if (kv_add_d(1.5, 2.25) != 3.75) return 4;
    if (!std::signbit(kv_id_d(-0.0))) return 5;
    if (!std::isnan(kv_id_f(std::numeric_limits<float>::quiet_NaN()))) return 6;
    if (!std::isinf(kv_id_d(-std::numeric_limits<double>::infinity()))) return 7;
    if (!kv_gt_d(9.0, 1.0) || kv_gt_d(1.0, 9.0)) return 8;
    if (kv_spill_f(2.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 40.0f) != 42.0f) return 9;
    std::cout << "cpp17_v02_scalars ok\n";
    return 0;
}
"#;

#[test]
fn cli_v02_bool_float_double_roundtrip_static_and_shared_c11_and_cpp17() {
    let dir = TempDir::create("roundtrip");
    let source = dir.path().join("v02_scalars.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, SCALARS_SOURCE).expect("write v02_scalars.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let built = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v02_scalars",
            "--export",
            "invertBool:kv_invert",
            "--export",
            "xorBool:kv_xor",
            "--export",
            "selectDouble:kv_select",
            "--export",
            "addFloat:kv_add_f",
            "--export",
            "identityFloat:kv_id_f",
            "--export",
            "addDouble:kv_add_d",
            "--export",
            "identityDouble:kv_id_d",
            "--export",
            "isGreaterDouble:kv_gt_d",
            "--export",
            "spillFloats:kv_spill_f",
            "--export",
            "mixedRegisterSpill:kv_mixed",
            "--out-dir",
            dist_str,
        ]);
        assert_eq!(
            built.status.code(),
            Some(0),
            "{kind} v0.2 scalar build failed:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v02_scalars.h")).expect("read v02_scalars.h");
    assert!(
        header.contains("#include <stdint.h>\n#include <stdbool.h>\n"),
        "header with bool exports must include <stdbool.h>:\n{header}"
    );
    assert!(header.contains("KOVEN_API bool kv_invert(bool arg0);"));
    assert!(header.contains("KOVEN_API float kv_add_f(float arg0, float arg1);"));
    assert!(header.contains("KOVEN_API double kv_add_d(double arg0, double arg1);"));
    assert!(header.contains("KOVEN_API bool kv_gt_d(double arg0, double arg1);"));

    // Strict C11 host (static + shared)
    let c_host = dir.path().join("host.c");
    fs::write(&c_host, C11_SCALARS_HOST).expect("write host.c");

    let c_static = dir.path().join("c_static");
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
        .arg(&c_host)
        .arg(dist.join("libv02_scalars.a"))
        .arg("-o")
        .arg(&c_static)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc_static.status.success(),
        "C11 static compile failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_c_static = Command::new(&c_static).output().expect("run C11 static");
    assert_eq!(
        run_c_static.status.code(),
        Some(0),
        "C11 static failed:\n{}",
        String::from_utf8_lossy(&run_c_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v02_scalars ok"
    );

    let c_shared = dir.path().join("c_shared");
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
        .arg(&c_host)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv02_scalars")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc_shared.status.success(),
        "C11 shared compile failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_c_shared = Command::new(&c_shared).output().expect("run C11 shared");
    assert_eq!(
        run_c_shared.status.code(),
        Some(0),
        "C11 shared failed:\n{}",
        String::from_utf8_lossy(&run_c_shared.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v02_scalars ok"
    );

    // Strict C++17 host (static + shared)
    let cpp_host = dir.path().join("host.cpp");
    fs::write(&cpp_host, CPP17_SCALARS_HOST).expect("write host.cpp");

    let cpp_static = dir.path().join("cpp_static");
    let cxx_static = Command::new("c++")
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
        .arg(&cpp_host)
        .arg(dist.join("libv02_scalars.a"))
        .arg("-o")
        .arg(&cpp_static)
        .output()
        .expect("compile C++17 static host");
    assert!(
        cxx_static.status.success(),
        "C++17 static compile failed:\n{}",
        String::from_utf8_lossy(&cxx_static.stderr)
    );
    let run_cpp_static = Command::new(&cpp_static)
        .output()
        .expect("run C++17 static");
    assert_eq!(run_cpp_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp_static.stdout).trim(),
        "cpp17_v02_scalars ok"
    );

    let cpp_shared = dir.path().join("cpp_shared");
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
        .arg(&cpp_host)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv02_scalars")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared)
        .output()
        .expect("compile C++17 shared host");
    assert!(
        cxx_shared.status.success(),
        "C++17 shared compile failed:\n{}",
        String::from_utf8_lossy(&cxx_shared.stderr)
    );
    let run_cpp_shared = Command::new(&cpp_shared)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp_shared.stdout).trim(),
        "cpp17_v02_scalars ok"
    );
}

#[test]
fn cli_float_only_header_omits_stdbool_include() {
    let dir = TempDir::create("float-only-header");
    let source = dir.path().join("fp_only.ko");
    let dist = dir.path().join("dist");
    fs::write(
        &source,
        "fun addD(a: Double, b: Double): Double = a + b\nfun addF(a: Float, b: Float): Float = a + b\n",
    )
    .expect("write fp_only.ko");

    let built = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "fp_only",
        "--export",
        "addD:fp_add_d",
        "--export",
        "addF:fp_add_f",
        "--out-dir",
        dist.to_str().unwrap(),
    ]);
    assert_eq!(
        built.status.code(),
        Some(0),
        "fp_only build failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let header = fs::read_to_string(dist.join("fp_only.h")).expect("read fp_only.h");
    assert!(header.contains("#include <stdint.h>\n\n"));
    assert!(
        !header.contains("<stdbool.h>"),
        "float-only header must not include <stdbool.h>:\n{header}"
    );
}
