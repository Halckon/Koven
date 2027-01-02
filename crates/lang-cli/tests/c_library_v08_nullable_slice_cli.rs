//! End-to-end v0.8 test for nullable read-only slice view parameters
//! (`List<T>?`, `Array<T>?`, `List<S>?`) across C11 static and shared libraries,
//! including `present=false` ignoring bogus ptr/len, `NULL+0+true`, `nm -gU`
//! export whitelist, and runtime abort probes (bool byte 2, bad alignment, surrogate).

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
            "koven-c-lib-v08-opt-slice-{prefix}-{}-{nanos}-{id}",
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
                name.split("@@").next().unwrap_or(name)
            };
            symbols.insert(normalized.to_owned());
        }
    }
    symbols
}

fn assert_aborted_with(output: &Output, label: &str, expected_stderr: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(6),
            "expected SIGABRT for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(not(unix))]
    {
        assert!(
            !output.status.success(),
            "expected abort for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_stderr),
        "expected stderr containing {expected_stderr:?} for {label}, got:\n{stderr}"
    );
}

const SOURCE_KO: &str = r#"
value class Point(val x: Int, val y: Int)

fun optSumInt(xs: List<Int>?): Int {
    if (xs != null) {
        var total = 0
        for (v in xs) {
            total = total + v
        }
        return total
    }
    return -1
}

fun optSumDouble(xs: Array<Double>?): Double {
    if (xs != null) {
        var total = 0.0
        for (v in xs) {
            total = total + v
        }
        return total
    }
    return -1.0
}

fun optCountTrue(xs: List<Boolean>?): Int {
    if (xs != null) {
        var count = 0
        for (v in xs) {
            if (v) {
                count = count + 1
            }
        }
        return count
    }
    return -1
}

fun optCharLen(xs: List<Char>?): Int {
    if (xs != null) {
        var count = 0
        for (_ in xs) {
            count = count + 1
        }
        return count
    }
    return -1
}

fun optSumPoints(pts: List<Point>?): Int {
    if (pts != null) {
        var total = 0
        for (p in pts) {
            total = total + p.x + p.y
        }
        return total
    }
    return -1
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_slice.h"
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "abort-bool") == 0) {
        uint8_t bad_bool[1] = { 2 };
        (void)c_opt_count_true((const bool *)bad_bool, 1, true);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "abort-align") == 0) {
        _Alignas(int32_t) uint8_t buf[16] = { 0 };
        const int32_t *misaligned = (const int32_t *)(buf + 1);
        (void)c_opt_sum_int(misaligned, 1, true);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "abort-surrogate") == 0) {
        uint32_t bad_char[1] = { 0xD800 };
        (void)c_opt_char_len(bad_char, 1, true);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "abort-null-nonzero") == 0) {
        (void)c_opt_sum_int(NULL, 2, true);
        return 0;
    }

    /* present=false ignores bogus ptr/len */
    const uint8_t bogus[4] = { 0xff, 0x02, 0xfe, 0x03 };
    assert(c_opt_sum_int(NULL, 0, false) == -1);
    assert(c_opt_sum_int((const int32_t *)(bogus + 1), 999999, false) == -1);
    assert(c_opt_sum_double(NULL, 0, false) == -1.0);
    assert(c_opt_count_true((const bool *)bogus, 4, false) == -1);
    assert(c_opt_char_len((const uint32_t *)(bogus + 1), 10, false) == -1);
    assert(c_opt_sum_points((const Point *)(bogus + 1), 5, false) == -1);

    /* present=true allows NULL+0 as empty sequence */
    assert(c_opt_sum_int(NULL, 0, true) == 0);
    assert(c_opt_sum_double(NULL, 0, true) == 0.0);
    assert(c_opt_count_true(NULL, 0, true) == 0);
    assert(c_opt_char_len(NULL, 0, true) == 0);
    assert(c_opt_sum_points(NULL, 0, true) == 0);

    /* Non-empty scalar and POD slices */
    int32_t ints[] = { 10, -3, 7 };
    assert(c_opt_sum_int(ints, 3, true) == 14);
    double dbls[] = { 1.5, 2.25 };
    assert(fabs(c_opt_sum_double(dbls, 2, true) - 3.75) < 1e-9);
    bool bools[] = { true, false, true, true };
    assert(c_opt_count_true(bools, 4, true) == 3);
    uint32_t chars[] = { 'A', 0x4F60, 0x1F600 };
    assert(c_opt_char_len(chars, 3, true) == 3);
    Point pts[] = { { 1, 2 }, { 3, 4 } };
    assert(c_opt_sum_points(pts, 2, true) == 10);

    printf("c11_v08_opt_slice ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_slice_view_c11_static_shared_and_abort() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v08_opt_slice.ko");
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
            "v08_opt_slice",
            "--out-dir",
            dist_str,
            "--export",
            "optSumInt:c_opt_sum_int",
            "--export",
            "optSumDouble:c_opt_sum_double",
            "--export",
            "optCountTrue:c_opt_count_true",
            "--export",
            "optCharLen:c_opt_char_len",
            "--export",
            "optSumPoints:c_opt_sum_points",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    let exe_shared = dir.path().join("host_shared");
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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv08_opt_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_shared)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc.status.success(),
        "C11 shared link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe_shared).output().expect("run shared host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "shared run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v08_opt_slice ok"
    );

    for (arg, expected_stderr) in [
        (
            "abort-bool",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "abort-align",
            "misaligned pointer passed to C ABI sequence parameter",
        ),
        (
            "abort-surrogate",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "abort-null-nonzero",
            "null pointer passed with non-zero length to C ABI sequence parameter",
        ),
    ] {
        let abort_run = Command::new(&exe_shared)
            .arg(arg)
            .output()
            .expect("run abort probe");
        assert_aborted_with(&abort_run, arg, expected_stderr);
    }

    let exe_static = dir.path().join("host_static");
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
        .arg(dist.join("libv08_opt_slice.a"))
        .arg("-o")
        .arg(&exe_static)
        .output()
        .expect("compile C11 static host");
    assert!(cc_static.status.success());
    let run_static = Command::new(&exe_static).output().expect("run static host");
    assert_eq!(run_static.status.code(), Some(0));

    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libv08_opt_slice.dylib"
    } else {
        "libv08_opt_slice.so"
    });
    let expected_symbols: BTreeSet<String> = [
        "c_opt_sum_int",
        "c_opt_sum_double",
        "c_opt_count_true",
        "c_opt_char_len",
        "c_opt_sum_points",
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
        exported_global_symbols(&dist.join("libv08_opt_slice.a")),
        expected_symbols,
        "static library exported unexpected symbols"
    );
}
