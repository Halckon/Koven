//! End-to-end CLI tests verifying `signext`/`zeroext` ABI extensions across C ABI v0.5
//! read-only synchronous borrowed callback trampolines for narrow integers, 64-bit integers,
//! `Float`, and `Double`.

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
            "koven-c-lib-v05-cb-scalars-{prefix}-{}-{nanos}-{id}",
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

const CB_SCALARS_SRC: &str = r#"
fun mapByte(x: Byte, cb: (Byte) -> Byte): Byte = cb(x)

fun mapUByte(x: UByte, cb: (UByte) -> UByte): UByte = cb(x)

fun mapShort(x: Short, cb: (Short) -> Short): Short = cb(x)

fun mapUShort(x: UShort, cb: (UShort) -> UShort): UShort = cb(x)

fun mapLong(x: Long, cb: (Long) -> Long): Long = cb(x)

fun mapULong(x: ULong, cb: (ULong) -> ULong): ULong = cb(x)

fun mapFloat(x: Float, cb: (Float) -> Float): Float = cb(x)

fun mapDouble(x: Double, cb: (Double) -> Double): Double = cb(x)
"#;

const C11_CB_SCALARS_HOST: &str = r#"
#include "v05_cb_scalars.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>

static int8_t neg_byte(int8_t x, void *ud) {
    (void)ud;
    return (int8_t)(-x - 1);
}

static uint8_t bump_ubyte(uint8_t x, void *ud) {
    (void)ud;
    return (uint8_t)(x + 5u);
}

static int16_t neg_short(int16_t x, void *ud) {
    (void)ud;
    return (int16_t)(-x - 10);
}

static uint16_t bump_ushort(uint16_t x, void *ud) {
    (void)ud;
    return (uint16_t)(x + 1000u);
}

static int64_t add_long(int64_t x, void *ud) {
    return x + (*(const int64_t *)ud);
}

static uint64_t xor_ulong(uint64_t x, void *ud) {
    return x ^ (*(const uint64_t *)ud);
}

static float scale_float(float x, void *ud) {
    return x * (*(const float *)ud);
}

static double scale_double(double x, void *ud) {
    return x * (*(const double *)ud);
}

int main(void) {
    if (c_map_byte(-42, neg_byte, NULL) != 41) {
        fprintf(stderr, "map_byte mismatch\n");
        return 1;
    }
    if (c_map_ubyte(200u, bump_ubyte, NULL) != 205u) {
        fprintf(stderr, "map_ubyte mismatch\n");
        return 2;
    }
    if (c_map_short(-1000, neg_short, NULL) != 990) {
        fprintf(stderr, "map_short mismatch\n");
        return 3;
    }
    if (c_map_ushort(60000u, bump_ushort, NULL) != 61000u) {
        fprintf(stderr, "map_ushort mismatch\n");
        return 4;
    }

    int64_t delta = -9000000000LL;
    if (c_map_long(5000000000LL, add_long, &delta) != -4000000000LL) {
        fprintf(stderr, "map_long mismatch\n");
        return 5;
    }

    uint64_t mask = 0xFF00FF00FF00FF00ULL;
    if (c_map_ulong(0xF0F0F0F0F0F0F0F0ULL, xor_ulong, &mask) != 0x0FF00FF00FF00FF0ULL) {
        fprintf(stderr, "map_ulong mismatch\n");
        return 6;
    }

    float fmult = 2.5f;
    if (fabsf(c_map_float(4.0f, scale_float, &fmult) - 10.0f) > 1e-6f) {
        fprintf(stderr, "map_float mismatch\n");
        return 7;
    }

    double dmult = -0.25;
    if (fabs(c_map_double(12.0, scale_double, &dmult) - (-3.0)) > 1e-12) {
        fprintf(stderr, "map_double mismatch\n");
        return 8;
    }

    printf("c11_v05_cb_scalars ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_callback_narrow_int_and_float_extensions() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_cb_scalars.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CB_SCALARS_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_cb_scalars",
            "--out-dir",
            dist_str,
            "--export",
            "mapByte:c_map_byte",
            "--export",
            "mapUByte:c_map_ubyte",
            "--export",
            "mapShort:c_map_short",
            "--export",
            "mapUShort:c_map_ushort",
            "--export",
            "mapLong:c_map_long",
            "--export",
            "mapULong:c_map_ulong",
            "--export",
            "mapFloat:c_map_float",
            "--export",
            "mapDouble:c_map_double",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 cb scalars build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CB_SCALARS_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_cb_scalars.a"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v05_cb_scalars ok"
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
        .arg("-lv05_cb_scalars")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(cc_shared.status.success());
    let run_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c11_v05_cb_scalars ok"
    );
}
