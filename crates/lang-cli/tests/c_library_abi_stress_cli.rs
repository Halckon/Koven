//! End-to-end C ABI v0.1 stress tests: integer boundary extremes across all 8 fixed-width
//! types, stack-spilled (>8) arguments (wide and narrow signed/unsigned), and recursive /
//! loop control flow exported to C11 hosts for both static and shared libraries.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "koven-c-lib-stress-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

const STRESS_KOVEN_SOURCE: &str = r#"
fun echoI8(x: Byte): Byte = x
fun echoU8(x: UByte): UByte = x
fun echoI16(x: Short): Short = x
fun echoU16(x: UShort): UShort = x
fun echoI32(x: Int): Int = x
fun echoU32(x: UInt): UInt = x
fun echoI64(x: Long): Long = x
fun echoU64(x: ULong): ULong = x

fun sumTenI64(
    a0: Long,
    a1: Long,
    a2: Long,
    a3: Long,
    a4: Long,
    a5: Long,
    a6: Long,
    a7: Long,
    a8: Long,
    a9: Long
): Long = a0 + a1 + a2 + a3 + a4 + a5 + a6 + a7 + a8 + a9

fun pickSpilledI8(
    a0: Long,
    a1: Long,
    a2: Long,
    a3: Long,
    a4: Long,
    a5: Long,
    a6: Long,
    a7: Long,
    spilledI8: Byte,
    spilledU16: UShort
): Byte {
    val _keep = a0 + a1 + a2 + a3 + a4 + a5 + a6 + a7
    val _keepU = spilledU16
    return spilledI8
}

fun pickSpilledU16(
    a0: Long,
    a1: Long,
    a2: Long,
    a3: Long,
    a4: Long,
    a5: Long,
    a6: Long,
    a7: Long,
    spilledI8: Byte,
    spilledU16: UShort
): UShort {
    val _keep = a0 + a1 + a2 + a3 + a4 + a5 + a6 + a7
    val _keepB = spilledI8
    return spilledU16
}

fun fib(n: Int): Int {
    if (n <= 1) {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fun sumUpTo(n: Int): Int {
    var acc: Int = 0
    var i: Int = 1
    while (i <= n) {
        acc = acc + i
        i = i + 1
    }
    return acc
}
"#;

const STRESS_C_CLIENT: &str = r#"
#include "abi_stress.h"
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static void fail(const char *label) {
    fprintf(stderr, "FAIL %s\n", label);
    exit(1);
}

int main(void) {
    if (st_echo_i8(INT8_MIN) != INT8_MIN) fail("i8_min");
    if (st_echo_i8(INT8_MAX) != INT8_MAX) fail("i8_max");
    if (st_echo_u8(0u) != 0u) fail("u8_zero");
    if (st_echo_u8(UINT8_MAX) != UINT8_MAX) fail("u8_max");

    if (st_echo_i16(INT16_MIN) != INT16_MIN) fail("i16_min");
    if (st_echo_i16(INT16_MAX) != INT16_MAX) fail("i16_max");
    if (st_echo_u16(0u) != 0u) fail("u16_zero");
    if (st_echo_u16(UINT16_MAX) != UINT16_MAX) fail("u16_max");

    if (st_echo_i32(INT32_MIN) != INT32_MIN) fail("i32_min");
    if (st_echo_i32(INT32_MAX) != INT32_MAX) fail("i32_max");
    if (st_echo_u32(0u) != 0u) fail("u32_zero");
    if (st_echo_u32(UINT32_MAX) != UINT32_MAX) fail("u32_max");

    if (st_echo_i64(INT64_MIN) != INT64_MIN) fail("i64_min");
    if (st_echo_i64(INT64_MAX) != INT64_MAX) fail("i64_max");
    if (st_echo_u64(0ULL) != 0ULL) fail("u64_zero");
    if (st_echo_u64(UINT64_MAX) != UINT64_MAX) fail("u64_max");

    int64_t sum10 = st_sum_ten_i64(1, -2, 3, -4, 5, -6, 7, -8, 10000000000LL, -9999999900LL);
    if (sum10 != 96) fail("sum_ten_i64");

    int8_t sp_i8 = st_pick_spilled_i8(1, 2, 3, 4, 5, 6, 7, 8, INT8_MIN, UINT16_MAX);
    if (sp_i8 != INT8_MIN) fail("spilled_i8");

    uint16_t sp_u16 = st_pick_spilled_u16(1, 2, 3, 4, 5, 6, 7, 8, INT8_MIN, UINT16_MAX);
    if (sp_u16 != UINT16_MAX) fail("spilled_u16");

    if (st_fib(10) != 55) fail("fib_10");
    if (st_sum_up_to(100) != 5050) fail("sum_up_to_100");

    printf("abi_stress ok\n");
    return 0;
}
"#;

#[test]
fn cli_passes_boundary_extremes_stack_spilled_args_and_control_flow_in_static_and_shared_libs() {
    let dir = TempDir::create("extremes");
    let source = dir.path().join("stress.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, STRESS_KOVEN_SOURCE).expect("write stress.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let exports = [
        "--export",
        "echoI8:st_echo_i8",
        "--export",
        "echoU8:st_echo_u8",
        "--export",
        "echoI16:st_echo_i16",
        "--export",
        "echoU16:st_echo_u16",
        "--export",
        "echoI32:st_echo_i32",
        "--export",
        "echoU32:st_echo_u32",
        "--export",
        "echoI64:st_echo_i64",
        "--export",
        "echoU64:st_echo_u64",
        "--export",
        "sumTenI64:st_sum_ten_i64",
        "--export",
        "pickSpilledI8:st_pick_spilled_i8",
        "--export",
        "pickSpilledU16:st_pick_spilled_u16",
        "--export",
        "fib:st_fib",
        "--export",
        "sumUpTo:st_sum_up_to",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "abi_stress",
            "--out-dir",
            dist_str,
        ];
        args.extend_from_slice(&exports);
        let built = run_kovenc(&args);
        assert_eq!(
            built.status.code(),
            Some(0),
            "stress {kind} build failed:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let client_c = dir.path().join("stress_client.c");
    fs::write(&client_c, STRESS_C_CLIENT).expect("write stress_client.c");

    let static_exe = dir.path().join("stress_static");
    let cc_static = Command::new("cc")
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&client_c)
        .arg(dist.join("libabi_stress.a"))
        .arg("-o")
        .arg(&static_exe)
        .output()
        .expect("compile stress static client");
    assert!(
        cc_static.status.success(),
        "C11 stress static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&static_exe)
        .output()
        .expect("run stress static");
    assert_eq!(
        run_static.status.code(),
        Some(0),
        "stress static failed:\n{}",
        String::from_utf8_lossy(&run_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "abi_stress ok"
    );

    let shared_exe = dir.path().join("stress_shared");
    let cc_shared = Command::new("cc")
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&client_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-labi_stress")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&shared_exe)
        .output()
        .expect("compile stress shared client");
    assert!(
        cc_shared.status.success(),
        "C11 stress shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&shared_exe)
        .output()
        .expect("run stress shared");
    assert_eq!(
        run_shared.status.code(),
        Some(0),
        "stress shared failed:\n{}",
        String::from_utf8_lossy(&run_shared.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "abi_stress ok"
    );
}

const DLOPEN_MT_KOVEN_SOURCE: &str = r#"
fun hiddenHelper(x: Long, b: Long): Long = x + x + x + b

fun mixI64(a: Long, b: Long): Long = hiddenHelper(a, b)

fun fib(n: Int): Int {
    if (n <= 1) {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fun sumUpTo(n: Int): Int {
    var acc: Int = 0
    var i: Int = 1
    while (i <= n) {
        acc = acc + i
        i = i + 1
    }
    return acc
}
"#;

const DLOPEN_MT_C_CLIENT: &str = r#"
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int32_t (*fib_fn)(int32_t);
typedef int32_t (*sum_fn)(int32_t);
typedef int64_t (*mix_fn)(int64_t, int64_t);

struct WorkerCtx {
    int tid;
    fib_fn fib;
    sum_fn sum_up_to;
    mix_fn mix_i64;
    int failed;
};

static void *worker_main(void *arg) {
    struct WorkerCtx *ctx = (struct WorkerCtx *)arg;
    for (int iter = 0; iter < 200; ++iter) {
        if (ctx->fib(10) != 55) {
            ctx->failed = 1;
            return NULL;
        }
        if (ctx->sum_up_to(100) != 5050) {
            ctx->failed = 2;
            return NULL;
        }
        int64_t a = (int64_t)ctx->tid * 1000LL + (int64_t)iter;
        int64_t b = (int64_t)iter - 50LL;
        int64_t expected = a * 3LL + b;
        if (ctx->mix_i64(a, b) != expected) {
            ctx->failed = 3;
            return NULL;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s <libpath>\n", argv[0]);
        return 2;
    }

    void *handle = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
        fprintf(stderr, "dlopen failed: %s\n", dlerror());
        return 1;
    }

    void *raw_fib = dlsym(handle, "mt_fib");
    void *raw_sum = dlsym(handle, "mt_sum_up_to");
    void *raw_mix = dlsym(handle, "mt_mix_i64");
    if (!raw_fib || !raw_sum || !raw_mix) {
        fprintf(stderr, "missing expected exported symbol\n");
        dlclose(handle);
        return 1;
    }

    if (dlsym(handle, "hiddenHelper") != NULL) {
        fprintf(stderr, "unexported helper leaked into dynamic symbol table\n");
        dlclose(handle);
        return 1;
    }
    if (dlsym(handle, "main") != NULL) {
        fprintf(stderr, "unexpected main symbol in shared library\n");
        dlclose(handle);
        return 1;
    }

    fib_fn fib = NULL;
    sum_fn sum_up_to = NULL;
    mix_fn mix_i64 = NULL;
    memcpy(&fib, &raw_fib, sizeof(fib));
    memcpy(&sum_up_to, &raw_sum, sizeof(sum_up_to));
    memcpy(&mix_i64, &raw_mix, sizeof(mix_i64));

    pthread_t threads[8];
    struct WorkerCtx ctxs[8];
    for (int i = 0; i < 8; ++i) {
        ctxs[i].tid = i;
        ctxs[i].fib = fib;
        ctxs[i].sum_up_to = sum_up_to;
        ctxs[i].mix_i64 = mix_i64;
        ctxs[i].failed = 0;
        if (pthread_create(&threads[i], NULL, worker_main, &ctxs[i]) != 0) {
            fprintf(stderr, "pthread_create failed\n");
            dlclose(handle);
            return 1;
        }
    }

    for (int i = 0; i < 8; ++i) {
        pthread_join(threads[i], NULL);
        if (ctxs[i].failed != 0) {
            fprintf(stderr, "worker %d failed with code %d\n", i, ctxs[i].failed);
            dlclose(handle);
            return 1;
        }
    }

    if (dlclose(handle) != 0) {
        fprintf(stderr, "dlclose failed: %s\n", dlerror());
        return 1;
    }

    printf("dlopen_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_supports_dlopen_dlsym_and_multithreaded_concurrent_calls() {
    let dir = TempDir::create("dlopen-mt");
    let source = dir.path().join("mt.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, DLOPEN_MT_KOVEN_SOURCE).expect("write mt.ko");

    let built = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "mt_koven",
        "--export",
        "fib:mt_fib",
        "--export",
        "sumUpTo:mt_sum_up_to",
        "--export",
        "mixI64:mt_mix_i64",
        "--out-dir",
        dist.to_str().unwrap(),
    ]);
    assert_eq!(
        built.status.code(),
        Some(0),
        "mt shared build failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let shared_lib = dist.join(if cfg!(target_os = "macos") {
        "libmt_koven.dylib"
    } else {
        "libmt_koven.so"
    });
    assert!(shared_lib.is_file(), "missing {}", shared_lib.display());

    let client_c = dir.path().join("dlopen_mt.c");
    fs::write(&client_c, DLOPEN_MT_C_CLIENT).expect("write dlopen_mt.c");
    let exe = dir.path().join("dlopen_mt");

    let mut cc = Command::new("cc");
    cc.args([
        "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-pthread",
    ])
    .arg(&client_c)
    .arg("-o")
    .arg(&exe);
    if cfg!(target_os = "linux") {
        cc.arg("-ldl");
    }
    let cc_out = cc.output().expect("compile dlopen_mt client");
    assert!(
        cc_out.status.success(),
        "compile dlopen_mt failed:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let run = Command::new(&exe)
        .arg(&shared_lib)
        .output()
        .expect("run dlopen_mt");
    assert_eq!(
        run.status.code(),
        Some(0),
        "dlopen_mt run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "dlopen_mt ok");
}
