//! End-to-end CLI tests for C ABI v1.0 `inout T?` and `inout S?` parameters:
//! - Maps `inout x: T?` -> `T *argN_val, bool *argN_present`
//! - Maps `inout p: S?` -> `S *argN_val, bool *argN_present`
//! - Verifies `null -> value`, `value -> value`, `value -> null` (leaving `*val` untouched)
//! - Verifies `Boolean` normalization (entry byte 2 -> true, exit 0/1) and `Char` Unicode checks
//! - Verifies runtime abort probes (`val == NULL`, `present == NULL`, surrogate when `present=true`)
//! - Verifies exact shared-library exported symbol whitelist via `support/c_library.rs`
//! - Compiles and runs under strict C11 and C++17 (`-Wall -Wextra -Werror -Wpedantic`).

#[path = "support/c_library.rs"]
mod c_library_support;

use c_library_support::{assert_aborted_with, exported_global_symbols};
use std::{
    collections::BTreeSet,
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
            "koven-c-lib-v10-inout-opt-{prefix}-{}-{nanos}-{id}",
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
value class Point(val x: Double, val y: Double)
value class FlagChar(val flag: Boolean, val ch: Char)

fun stepOptInt(inout x: Int?, clear: Boolean): Int {
    if (clear) {
        x = null
        return -1
    }
    if (x == null) {
        x = 42
        return 42
    }
    val next = x + 5
    x = next
    return next
}

fun toggleOptBool(inout b: Boolean?): Int {
    if (b == null) {
        b = true
        return 1
    }
    val cur = b
    b = !cur
    if (cur) { return 2 }
    return 3
}

fun bumpOptChar(inout c: Char?): Int {
    if (c == null) {
        c = 'Z'
        return 0
    }
    if (c == 'A') {
        c = 'B'
        return 1
    }
    c = null
    return 2
}

fun shiftOptPoint(inout p: Point?, dx: Double, dy: Double, clear: Boolean): Boolean {
    if (clear) {
        p = null
        return false
    }
    if (p == null) {
        p = Point(dx, dy)
        return true
    }
    p = Point(p.x + dx, p.y + dy)
    return true
}

fun flipOptFlagChar(inout fc: FlagChar?): Boolean {
    if (fc == null) {
        fc = FlagChar(true, 'K')
        return false
    }
    fc = FlagChar(!fc.flag, 'Q')
    return true
}
"#;

const C11_HOST: &str = r#"
#include "v10_inout_opt.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int approx(double a, double b) {
    return fabs(a - b) < 1e-9;
}

int main(int argc, char **argv) {
    if (argc == 2) {
        int32_t v = 7;
        bool p = true;
        if (strcmp(argv[1], "null_val") == 0) {
            (void)c_step_opt_int(NULL, &p, false);
            return 0;
        }
        if (strcmp(argv[1], "null_present") == 0) {
            (void)c_step_opt_int(&v, NULL, false);
            return 0;
        }
        if (strcmp(argv[1], "null_pod_val") == 0) {
            (void)c_shift_opt_point(NULL, &p, 1.0, 2.0, false);
            return 0;
        }
        if (strcmp(argv[1], "null_pod_present") == 0) {
            Point pt = { 0.0, 0.0 };
            (void)c_shift_opt_point(&pt, NULL, 1.0, 2.0, false);
            return 0;
        }
        if (strcmp(argv[1], "bad_surrogate") == 0) {
            uint32_t ch = 0xD800u;
            bool present = true;
            (void)c_bump_opt_char(&ch, &present);
            return 0;
        }
    }

    // 1. inout Int?
    int32_t iv = 999;
    bool ip = false;
    if (c_step_opt_int(&iv, &ip, false) != 42 || !ip || iv != 42) return 1;
    if (c_step_opt_int(&iv, &ip, false) != 47 || !ip || iv != 47) return 2;
    iv = 1234;
    if (c_step_opt_int(&iv, &ip, true) != -1 || ip || iv != 1234) return 3;

    // 2. inout Boolean? (with dirty byte 2 normalized to true on entry)
    bool bv = false;
    bool bp = false;
    if (c_toggle_opt_bool(&bv, &bp) != 1 || !bp || !bv) return 4;
    uint8_t dirty = 2u;
    memcpy(&bv, &dirty, 1);
    memcpy(&bp, &dirty, 1);
    if (c_toggle_opt_bool(&bv, &bp) != 2 || !bp || bv) return 5;
    uint8_t out_b = 99u;
    uint8_t out_p = 99u;
    memcpy(&out_b, &bv, 1);
    memcpy(&out_p, &bp, 1);
    if (out_b != 0u || out_p != 1u) return 6;

    // 3. inout Char? (surrogate ignored when present=false)
    uint32_t cv = 0xD800u;
    bool cp = false;
    if (c_bump_opt_char(&cv, &cp) != 0 || !cp || cv != 'Z') return 7;
    cv = 'A';
    if (c_bump_opt_char(&cv, &cp) != 1 || !cp || cv != 'B') return 8;
    cv = 'X';
    if (c_bump_opt_char(&cv, &cp) != 2 || cp || cv != 'X') return 9;

    // 4. inout Point?
    Point pt = { 99.0, -99.0 };
    bool pp = false;
    if (!c_shift_opt_point(&pt, &pp, 2.0, 3.0, false) || !pp || !approx(pt.x, 2.0) || !approx(pt.y, 3.0)) return 10;
    if (!c_shift_opt_point(&pt, &pp, 1.5, -0.5, false) || !pp || !approx(pt.x, 3.5) || !approx(pt.y, 2.5)) return 11;
    pt.x = 77.0;
    pt.y = 88.0;
    if (c_shift_opt_point(&pt, &pp, 0.0, 0.0, true) || pp || !approx(pt.x, 77.0) || !approx(pt.y, 88.0)) return 12;

    // 5. inout FlagChar?
    FlagChar fc = { false, 'X' };
    bool fcp = false;
    if (c_flip_opt_flag_char(&fc, &fcp) || !fcp || !fc.flag || fc.ch != 'K') return 13;
    memcpy(&fc.flag, &dirty, 1);
    if (!c_flip_opt_flag_char(&fc, &fcp) || !fcp || fc.flag || fc.ch != 'Q') return 14;
    memcpy(&out_b, &fc.flag, 1);
    if (out_b != 0u) return 15;

    printf("c11_v10_inout_opt ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v10_inout_opt.h"
#include <cmath>
#include <iostream>

int main() {
    int32_t x = 0;
    bool xp = false;
    if (c_step_opt_int(&x, &xp, false) != 42 || !xp || x != 42) return 1;
    Point pt{0.0, 0.0};
    bool pp = false;
    if (!c_shift_opt_point(&pt, &pp, 3.0, 4.0, false) || !pp || std::fabs(pt.x - 3.0) > 1e-9) return 2;
    if (c_shift_opt_point(&pt, &pp, 0.0, 0.0, true) || pp) return 3;
    std::cout << "cpp17_v10_inout_opt ok\n";
    return 0;
}
"#;

#[test]
fn cli_v10_inout_nullable_scalars_and_pod_structs() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("inout_opt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            kind,
            "--lib-name",
            "v10_inout_opt",
            "--out-dir",
            dist_str,
            "--export",
            "stepOptInt:c_step_opt_int",
            "--export",
            "toggleOptBool:c_toggle_opt_bool",
            "--export",
            "bumpOptChar:c_bump_opt_char",
            "--export",
            "shiftOptPoint:c_shift_opt_point",
            "--export",
            "flipOptFlagChar:c_flip_opt_flag_char",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v10_inout_opt.h")).expect("read header");
    for expected in [
        "#include <stdbool.h>",
        "KOVEN_API int32_t c_step_opt_int(int32_t *arg0_val, bool *arg0_present, bool arg1);",
        "KOVEN_API int32_t c_toggle_opt_bool(bool *arg0_val, bool *arg0_present);",
        "KOVEN_API int32_t c_bump_opt_char(uint32_t *arg0_val, bool *arg0_present);",
        "KOVEN_API bool c_shift_opt_point(Point *arg0_val, bool *arg0_present, double arg1, double arg2, bool arg3);",
        "KOVEN_API bool c_flip_opt_flag_char(FlagChar *arg0_val, bool *arg0_present);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let shared_ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let shared_lib = dist.join(format!("libv10_inout_opt.{shared_ext}"));
    let syms = exported_global_symbols(&shared_lib);
    let expected_syms: BTreeSet<String> = [
        "c_bump_opt_char",
        "c_flip_opt_flag_char",
        "c_shift_opt_point",
        "c_step_opt_int",
        "c_toggle_opt_bool",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(syms, expected_syms, "unexpected exports: {syms:?}");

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
        .arg(dist.join("libv10_inout_opt.a"))
        .arg("-lm")
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 static");
    assert!(
        cc.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(
        run_c.status.code(),
        Some(0),
        "C11 host failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_c.stdout),
        String::from_utf8_lossy(&run_c.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v10_inout_opt ok"
    );

    for (probe, expected_msg) in [
        (
            "null_val",
            "null value pointer passed to C ABI inout nullable parameter",
        ),
        (
            "null_present",
            "null present pointer passed to C ABI inout nullable parameter",
        ),
        (
            "null_pod_val",
            "null value pointer passed to C ABI inout nullable struct parameter",
        ),
        (
            "null_pod_present",
            "null present pointer passed to C ABI inout nullable struct parameter",
        ),
        (
            "bad_surrogate",
            "invalid Unicode scalar value passed to C ABI",
        ),
    ] {
        let out = Command::new(&exe_c)
            .arg(probe)
            .output()
            .expect("run abort probe");
        assert_aborted_with(&out, probe, expected_msg);
    }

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
        .arg("-lv10_inout_opt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 shared");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v10_inout_opt ok"
    );
}
