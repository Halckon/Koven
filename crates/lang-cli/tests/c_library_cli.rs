//! End-to-end CLI tests for `kovenc build <source.ko> --lib-kind static|shared ...`.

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
            "koven-c-lib-cli-{prefix}-{}-{nanos}-{id}",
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

fn exported_global_symbols(path: &Path) -> BTreeSet<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(path)
            .output()
            .expect("run nm -gU")
    } else {
        Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(path)
            .output()
            .expect("run nm -g --defined-only")
    };
    assert!(
        output.status.success(),
        "nm failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut symbols = BTreeSet::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (sym_type, name) = match (parts.next(), parts.next()) {
            (Some(ty), Some(sym)) => (ty, sym),
            (Some(sym), None) => (first, sym),
            _ => continue,
        };
        if sym_type == "T" {
            let normalized = if cfg!(target_os = "macos") {
                name.strip_prefix('_').unwrap_or(name)
            } else {
                name
            };
            symbols.insert(normalized.to_owned());
        }
    }
    symbols
}

const LIBRARY_SOURCE: &str = r#"
fun internalBias(x: Int): Int = x + 1

fun addI32(a: Int, b: Int): Int = internalBias(a) + b - 1

fun subI8(a: Byte, b: Byte): Byte = a - b

fun addU8(a: UByte, b: UByte): UByte = a + b

fun addI16(a: Short, b: Short): Short = a + b

fun addU16(a: UShort, b: UShort): UShort = a + b

fun addU32(a: UInt, b: UInt): UInt = a + b

fun addI64(a: Long, b: Long): Long = a + b

fun addU64(a: ULong, b: ULong): ULong = a + b

fun sumEight(
    a: Long,
    b: Long,
    c: Long,
    d: Long,
    e: Long,
    f: Long,
    g: Long,
    h: Long
): Long = a + b + c + d + e + f + g + h

fun noop(x: Int): Unit {
    val _unused = internalBias(x)
}

fun unsupportedList(): List<Int> = listOf(1, 2)
"#;

const C_HOST_CLIENT: &str = r#"
#include "demo_koven_abi.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static void check_i64(const char *label, int64_t got, int64_t want) {
    if (got != want) {
        fprintf(stderr, "FAIL %s: got=%lld want=%lld\n", label, (long long)got, (long long)want);
        exit(1);
    }
}

static void check_u64(const char *label, uint64_t got, uint64_t want) {
    if (got != want) {
        fprintf(stderr, "FAIL %s: got=%llu want=%llu\n", label, (unsigned long long)got, (unsigned long long)want);
        exit(1);
    }
}

int main(void) {
    check_i64("add_i32", demo_add_i32(-17, 59), 42);
    check_i64("sub_i8", demo_sub_i8(-5, 7), -12);
    check_u64("add_u8", demo_add_u8(200u, 55u), 255u);
    check_i64("add_i16", demo_add_i16(-1000, 2345), 1345);
    check_u64("add_u16", demo_add_u16(40000u, 25535u), 65535u);
    check_u64("add_u32", demo_add_u32(3000000000u, 1000000000u), 4000000000u);
    check_i64("add_i64", demo_add_i64(-1000000000000LL, 2500000000000LL), 1500000000000LL);
    check_u64("add_u64", demo_add_u64(10000000000000ULL, 5000000000000ULL), 15000000000000ULL);
    check_i64("sum_eight", demo_sum_eight(1, 2, 3, 4, 5, 6, 7, 8), 36);
    demo_noop(99);
    printf("c_host_client ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_static_and_shared_c_libraries_and_preserves_artifacts_on_failure() {
    let dir = TempDir::create("e2e");
    let source = dir.path().join("math_lib.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, LIBRARY_SOURCE).expect("write .ko source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let common_exports = [
        "--export",
        "addI32:demo_add_i32",
        "--export",
        "subI8:demo_sub_i8",
        "--export",
        "addU8:demo_add_u8",
        "--export",
        "addI16:demo_add_i16",
        "--export",
        "addU16:demo_add_u16",
        "--export",
        "addU32:demo_add_u32",
        "--export",
        "addI64:demo_add_i64",
        "--export",
        "addU64:demo_add_u64",
        "--export",
        "sumEight:demo_sum_eight",
        "--export",
        "noop:demo_noop",
    ];

    // 1. Build static library (.a) + header (.h)
    let mut static_args = vec![
        "build",
        source_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "demo_koven",
        "--header-name",
        "demo_koven_abi.h",
        "--out-dir",
        dist_str,
    ];
    static_args.extend_from_slice(&common_exports);
    let static_out = run_kovenc(&static_args);
    assert_eq!(
        static_out.status.code(),
        Some(0),
        "static build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&static_out.stdout),
        String::from_utf8_lossy(&static_out.stderr),
    );

    // 2. Build shared library (.dylib / .so) + header (.h)
    let mut shared_args = vec![
        "build",
        source_str,
        "--lib-kind",
        "shared",
        "--lib-name",
        "demo_koven",
        "--header-name",
        "demo_koven_abi.h",
        "--out-dir",
        dist_str,
    ];
    shared_args.extend_from_slice(&common_exports);
    let shared_out = run_kovenc(&shared_args);
    assert_eq!(
        shared_out.status.code(),
        Some(0),
        "shared build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&shared_out.stdout),
        String::from_utf8_lossy(&shared_out.stderr),
    );

    let header_path = dist.join("demo_koven_abi.h");
    let static_path = dist.join("libdemo_koven.a");
    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libdemo_koven.dylib"
    } else {
        "libdemo_koven.so"
    });
    assert!(header_path.is_file(), "missing header");
    assert!(static_path.is_file(), "missing static library");
    assert!(shared_path.is_file(), "missing shared library");

    // 3. Verify whitelist-only external symbols (no internalBias, no main, no unsupportedChar)
    let expected_symbols: BTreeSet<String> = [
        "demo_add_i32",
        "demo_sub_i8",
        "demo_add_u8",
        "demo_add_i16",
        "demo_add_u16",
        "demo_add_u32",
        "demo_add_i64",
        "demo_add_u64",
        "demo_sum_eight",
        "demo_noop",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        exported_global_symbols(&shared_path),
        expected_symbols,
        "shared library exported unexpected symbols"
    );
    assert_eq!(
        exported_global_symbols(&static_path),
        expected_symbols,
        "static library exported unexpected symbols"
    );

    // 4. Verify DWARF debug info is emitted for the library without synthesizing `main`
    if cfg!(target_os = "macos") {
        let dwarf = Command::new("dwarfdump")
            .arg(&static_path)
            .output()
            .expect("run dwarfdump");
        assert!(dwarf.status.success(), "dwarfdump failed");
        let dump = String::from_utf8_lossy(&dwarf.stdout);
        assert!(
            dump.contains("DW_TAG_compile_unit"),
            "expected DWARF compile unit in static library"
        );
        assert!(
            !dump.contains("DW_AT_name\t(\"main\")"),
            "library DWARF must not synthesize a fake main"
        );
    }

    // 5. Compile and execute a real C11 host client against BOTH .a and .dylib/.so
    let host_c = dir.path().join("host_client.c");
    fs::write(&host_c, C_HOST_CLIENT).expect("write host_client.c");

    let static_exe = dir.path().join("host_static");
    let cc_static = Command::new("cc")
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&host_c)
        .arg(&static_path)
        .arg("-o")
        .arg(&static_exe)
        .output()
        .expect("compile C host against static lib");
    assert!(
        cc_static.status.success(),
        "C compile/link against static lib failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&static_exe).output().expect("run static host");
    assert_eq!(
        run_static.status.code(),
        Some(0),
        "static host failed:\n{}",
        String::from_utf8_lossy(&run_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c_host_client ok"
    );

    let shared_exe = dir.path().join("host_shared");
    let mut cc_shared_cmd = Command::new("cc");
    cc_shared_cmd
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-ldemo_koven")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&shared_exe);
    let cc_shared = cc_shared_cmd
        .output()
        .expect("compile C host against shared lib");
    assert!(
        cc_shared.status.success(),
        "C compile/link against shared lib failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&shared_exe).output().expect("run shared host");
    assert_eq!(
        run_shared.status.code(),
        Some(0),
        "shared host failed:\n{}",
        String::from_utf8_lossy(&run_shared.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c_host_client ok"
    );

    // 6. Snapshot artifacts, then run failing rebuilds and confirm byte-for-byte preservation
    let orig_header = fs::read(&header_path).expect("read header");
    let orig_static = fs::read(&static_path).expect("read static");
    let orig_shared = fs::read(&shared_path).expect("read shared");

    // 6a. Forbidden symbol name `main`
    let bad_main = run_kovenc(&[
        "build",
        source_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "demo_koven",
        "--header-name",
        "demo_koven_abi.h",
        "--out-dir",
        dist_str,
        "--export",
        "addI32:main",
    ]);
    assert_ne!(
        bad_main.status.code(),
        Some(0),
        "exporting `main` must fail"
    );

    // 6b. Unsupported return type (`List<Int>`)
    let bad_type = run_kovenc(&[
        "build",
        source_str,
        "--lib-kind",
        "shared",
        "--lib-name",
        "demo_koven",
        "--header-name",
        "demo_koven_abi.h",
        "--out-dir",
        dist_str,
        "--export",
        "unsupportedList:demo_bad_list",
    ]);
    assert_ne!(
        bad_type.status.code(),
        Some(0),
        "exporting List-returning function must fail"
    );

    // 6c. Missing exported function
    let bad_missing = run_kovenc(&[
        "build",
        source_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "demo_koven",
        "--header-name",
        "demo_koven_abi.h",
        "--out-dir",
        dist_str,
        "--export",
        "doesNotExist:demo_missing",
    ]);
    assert_ne!(
        bad_missing.status.code(),
        Some(0),
        "exporting missing function must fail"
    );

    assert_eq!(
        fs::read(&header_path).expect("re-read header"),
        orig_header,
        "failed rebuild modified existing header"
    );
    assert_eq!(
        fs::read(&static_path).expect("re-read static"),
        orig_static,
        "failed rebuild modified existing static archive"
    );
    assert_eq!(
        fs::read(&shared_path).expect("re-read shared"),
        orig_shared,
        "failed rebuild modified existing shared library"
    );
}

const LIB_ALPHA_SOURCE: &str = r#"
fun internalBias(x: Int): Int = x + 10
fun alphaCalc(a: Int, b: Int): Int = internalBias(a) + b
"#;

const LIB_BETA_SOURCE: &str = r#"
fun internalBias(x: Int): Int = x + 20
fun betaCalc(a: Int, b: Int): Int = internalBias(a) - b
"#;

const COLINK_C_CLIENT: &str = r#"
#include "alpha_koven_abi.h"
#include "beta_koven_abi.h"
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    int32_t a = alpha_calc(3, 4);   /* (3 + 10) + 4 = 17 */
    int32_t b = beta_calc(3, 4);    /* (3 + 20) - 4 = 19 */
    if (a != 17 || b != 19) {
        fprintf(stderr, "FAIL colink: alpha=%d beta=%d\n", (int)a, (int)b);
        return 1;
    }
    printf("colink ok\n");
    return 0;
}
"#;

#[test]
fn cli_colinks_two_independent_static_libraries_with_same_internal_helper_name() {
    let dir = TempDir::create("colink");
    let alpha_src = dir.path().join("alpha.ko");
    let beta_src = dir.path().join("beta.ko");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();
    fs::write(&alpha_src, LIB_ALPHA_SOURCE).expect("write alpha.ko");
    fs::write(&beta_src, LIB_BETA_SOURCE).expect("write beta.ko");

    let alpha_out = run_kovenc(&[
        "build",
        alpha_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "alpha_koven",
        "--header-name",
        "alpha_koven_abi.h",
        "--export",
        "alphaCalc:alpha_calc",
        "--out-dir",
        dist_str,
    ]);
    assert_eq!(
        alpha_out.status.code(),
        Some(0),
        "alpha static build failed:\n{}",
        String::from_utf8_lossy(&alpha_out.stderr)
    );

    let beta_out = run_kovenc(&[
        "build",
        beta_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "beta_koven",
        "--header-name",
        "beta_koven_abi.h",
        "--export",
        "betaCalc:beta_calc",
        "--out-dir",
        dist_str,
    ]);
    assert_eq!(
        beta_out.status.code(),
        Some(0),
        "beta static build failed:\n{}",
        String::from_utf8_lossy(&beta_out.stderr)
    );

    // Pin exact v0.1 public header prototypes for both libraries.
    let alpha_h = fs::read_to_string(dist.join("alpha_koven_abi.h")).expect("read alpha header");
    let beta_h = fs::read_to_string(dist.join("beta_koven_abi.h")).expect("read beta header");
    assert!(
        alpha_h.contains("KOVEN_API int32_t alpha_calc(int32_t arg0, int32_t arg1);"),
        "unexpected alpha header:\n{alpha_h}"
    );
    assert!(
        beta_h.contains("KOVEN_API int32_t beta_calc(int32_t arg0, int32_t arg1);"),
        "unexpected beta header:\n{beta_h}"
    );

    let host_c = dir.path().join("colink_client.c");
    let host_bin = dir.path().join("colink_client");
    fs::write(&host_c, COLINK_C_CLIENT).expect("write colink_client.c");
    let cc = Command::new("cc")
        .args([
            "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I", dist_str,
        ])
        .arg(&host_c)
        .arg(dist.join("libalpha_koven.a"))
        .arg(dist.join("libbeta_koven.a"))
        .arg("-o")
        .arg(&host_bin)
        .output()
        .expect("link two independent static libs");
    assert!(
        cc.status.success(),
        "C11 colink failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&host_bin).output().expect("run colink client");
    assert_eq!(
        run.status.code(),
        Some(0),
        "colink client failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "colink ok");
}

#[test]
fn cli_help_documents_c_library_build_flags() {
    let help = run_kovenc(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(
        stdout.contains("--lib-kind <static|shared>")
            && stdout.contains("--lib-name <name>")
            && stdout.contains("--export <fn[:c_name]>...")
            && stdout.contains("--project <project.toml> --lib-kind <static|shared>")
            && stdout.contains("--out-dir <dir>"),
        "kovenc --help missing C library build flags:\n{stdout}"
    );
}
