//! Realistic multi-file `[c-library]` end-to-end integration test combining C ABI v0.3/v0.4/v0.5:
//! - Declarative `project.toml` with `[c-library]` and `pkg-config = true`
//! - `value class Entry` (mixed `Boolean` + `Char` + `Double` POD struct)
//! - Opaque resource handle `class Ledger` (`Koven_Ledger*`, `Koven_Ledger**`, `Ledger_free`)
//! - `inout String` combined with borrowed handle (`const Koven_Ledger *`) and scalar `out_val`
//! - Read-only `List<Double>` slice view combined with synchronous borrowed callback
//! - C callback returning non-canonical `bool` byte (e.g. `2`), verifying normalization to `true`
//! - Consumed by C11 static/shared, C++17 shared, and Python `ctypes` against the built shared lib.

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
            "koven-c-lib-v05-combined-{prefix}-{}-{nanos}-{id}",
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

const PROJECT_TOML: &str = r#"schema = "koven.project"
version = 1

[project]
name = "v05_ledger_demo"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "v05_ledger"
header-name = "ledger_api.h"
out-dir = "dist"
pkg-config = true
exports = [
    "api.createLedger:ledger_create",
    "api.recordEntry:ledger_record",
    "api.ledgerTotal:ledger_total",
    "api.tagAndCount:ledger_tag_and_count",
    "api.filterSum:ledger_filter_sum",
    "api.checkWithCallback:ledger_check_cb",
]
"#;

const MODEL_TYPES_KO: &str = r#"package model

value class Entry(val active: Boolean, val tag: Char, val amount: Double)

class Ledger(var total: Double, var count: Int)
"#;

const API_LEDGER_KO: &str = r#"package api

import model.Entry
import model.Ledger

fun createLedger(initial: Double): Ledger {
    return Ledger(initial, 0)
}

fun recordEntry(inout ledger: Ledger, entry: Entry): Double {
    if (entry.active) {
        ledger.total = ledger.total + entry.amount
        ledger.count = ledger.count + 1
    }
    return ledger.total
}

fun ledgerTotal(ledger: Ledger): Double {
    return ledger.total
}

fun tagAndCount(inout label: String, ledger: Ledger): Int {
    label = label + ":" + "ok"
    return ledger.count
}

fun filterSum(values: List<Double>, accept: (Double) -> Boolean): Double {
    var acc = 0.0
    var i = 0
    while (i < values.size) {
        val v = values[i]
        if (accept(v)) {
            acc = acc + v
        }
        i = i + 1
    }
    return acc
}

fun checkWithCallback(v: Double, pred: (Double) -> Boolean): Boolean {
    return pred(v)
}
"#;

const C11_COMBINED_HOST: &str = r#"
#include "ledger_api.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int approx(double a, double b) {
    return fabs(a - b) < 1e-9;
}

static bool accept_gt_threshold(double v, void *user_data) {
    double threshold = *(const double *)user_data;
    return v > threshold;
}

// Raw i8 callback returning non-canonical byte 2 (must normalize to `true` in trampoline).
static uint8_t raw_noncanonical_bool_cb(double v, void *user_data) {
    (void)user_data;
    return v > 0.0 ? 2u : 0u;
}

int main(void) {
    Ledger_free(NULL);

    Koven_Ledger *ledger = ledger_create(10.0);
    if (ledger == NULL) {
        fprintf(stderr, "ledger_create returned NULL\n");
        return 1;
    }

    // Active entry with non-canonical Boolean byte (2) and Unicode Char ('A')
    Entry e1;
    memset(&e1, 0, sizeof(e1));
    uint8_t dirty_true = 2u;
    memcpy(&e1.active, &dirty_true, sizeof(dirty_true));
    e1.tag = 0x41u;
    e1.amount = 15.5;
    double total = ledger_record(&ledger, &e1);
    if (!approx(total, 25.5)) {
        fprintf(stderr, "total after e1 mismatch: %f\n", total);
        Ledger_free(ledger);
        return 2;
    }

    // Inactive entry should be ignored
    Entry e2 = { false, 0x42u, 100.0 };
    total = ledger_record(&ledger, &e2);
    if (!approx(total, 25.5) || !approx(ledger_total(ledger), 25.5)) {
        fprintf(stderr, "total after e2 mismatch: %f\n", total);
        Ledger_free(ledger);
        return 3;
    }

    // inout String + borrowed opaque handle + scalar out_val return:
    // First probe with too-small buffer (status == 1, required length == 6).
    uint8_t small[4] = "abc";
    size_t len = 3;
    int32_t count = -1;
    int32_t rc = ledger_tag_and_count(small, sizeof(small), &len, ledger, &count);
    if (rc != 1 || len != 6) {
        fprintf(stderr, "small buffer mismatch: rc=%d len=%zu\n", rc, len);
        Ledger_free(ledger);
        return 4;
    }

    uint8_t full[16] = "abc";
    len = 3;
    count = -1;
    rc = ledger_tag_and_count(full, sizeof(full), &len, ledger, &count);
    if (rc != 0 || len != 6 || memcmp(full, "abc:ok", 6) != 0 || count != 1) {
        fprintf(stderr, "full buffer mismatch: rc=%d len=%zu count=%d\n", rc, len, count);
        Ledger_free(ledger);
        return 5;
    }

    // List<Double> slice view + read-only callback returning bool
    double vals[4] = { 1.0, 5.0, 2.0, 8.0 };
    double threshold = 3.0;
    double filtered = ledger_filter_sum(vals, 4, accept_gt_threshold, &threshold);
    if (!approx(filtered, 13.0)) {
        fprintf(stderr, "filter_sum mismatch: %f\n", filtered);
        Ledger_free(ledger);
        return 6;
    }

    // Non-canonical bool return byte from C callback must normalize to true (1).
    typedef bool (*bool_cb_t)(double, void *);
    bool_cb_t cb_ptr = NULL;
    uint8_t (*raw_ptr)(double, void *) = raw_noncanonical_bool_cb;
    memcpy(&cb_ptr, &raw_ptr, sizeof(cb_ptr));
    bool pos = ledger_check_cb(3.5, cb_ptr, NULL);
    bool neg = ledger_check_cb(-1.0, cb_ptr, NULL);
    if (!pos || neg) {
        fprintf(stderr, "bool callback normalization failed: pos=%d neg=%d\n", pos, neg);
        Ledger_free(ledger);
        return 7;
    }
    uint8_t pos_byte = 99u;
    memcpy(&pos_byte, &pos, sizeof(pos_byte));
    if (pos_byte != 1u) {
        fprintf(stderr, "expected normalized bool byte 1, got %u\n", pos_byte);
        Ledger_free(ledger);
        return 8;
    }

    Ledger_free(ledger);
    printf("c11_v05_combined ok\n");
    return 0;
}
"#;

const CPP17_COMBINED_HOST: &str = r#"
#include "ledger_api.h"
#include <cmath>
#include <cstdint>
#include <iostream>

int main() {
    Koven_Ledger *l = ledger_create(5.0);
    Entry e{true, 0x5Au, 7.5};
    if (std::fabs(ledger_record(&l, &e) - 12.5) > 1e-9) {
        Ledger_free(l);
        return 1;
    }
    double vals[3] = {2.0, 4.0, 6.0};
    double th = 3.0;
    auto pred = [](double v, void *ud) -> bool {
        return v >= *static_cast<double *>(ud);
    };
    if (std::fabs(ledger_filter_sum(vals, 3, pred, &th) - 10.0) > 1e-9) {
        Ledger_free(l);
        return 2;
    }
    Ledger_free(l);
    std::cout << "cpp17_v05_combined ok\n";
    return 0;
}
"#;

const PYTHON_CTYPES_HOST: &str = r#"
import ctypes
import math
import sys

lib_path = sys.argv[1]
lib = ctypes.CDLL(lib_path)

class Entry(ctypes.Structure):
    _fields_ = [
        ("active", ctypes.c_bool),
        ("tag", ctypes.c_uint32),
        ("amount", ctypes.c_double),
    ]

CB_TYPE = ctypes.CFUNCTYPE(ctypes.c_bool, ctypes.c_double, ctypes.c_void_p)

lib.ledger_create.argtypes = [ctypes.c_double]
lib.ledger_create.restype = ctypes.c_void_p

lib.ledger_record.argtypes = [ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(Entry)]
lib.ledger_record.restype = ctypes.c_double

lib.ledger_total.argtypes = [ctypes.c_void_p]
lib.ledger_total.restype = ctypes.c_double

lib.Ledger_free.argtypes = [ctypes.c_void_p]
lib.Ledger_free.restype = None

lib.ledger_filter_sum.argtypes = [ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, CB_TYPE, ctypes.c_void_p]
lib.ledger_filter_sum.restype = ctypes.c_double

h = ctypes.c_void_p(lib.ledger_create(2.5))
assert h.value is not None
e = Entry(True, ord('K'), 10.0)
assert math.isclose(lib.ledger_record(ctypes.byref(h), ctypes.byref(e)), 12.5)
assert math.isclose(lib.ledger_total(h), 12.5)
lib.Ledger_free(h)

vals = (ctypes.c_double * 3)(1.0, 5.0, 9.0)
cb = CB_TYPE(lambda v, _ud: v >= 5.0)
assert math.isclose(lib.ledger_filter_sum(vals, 3, cb, None), 14.0)
print("python_ctypes_v05 ok")
"#;

#[test]
fn multi_file_project_exports_combined_v05_c_library_for_c_cpp_and_python() {
    let tmp = TempDir::create("ledger");
    let proj_dir = tmp.path().join("ledger_proj");
    fs::create_dir_all(proj_dir.join("src/model")).expect("create model dir");
    fs::create_dir_all(proj_dir.join("src/api")).expect("create api dir");

    let manifest = proj_dir.join("project.toml");
    fs::write(&manifest, PROJECT_TOML).expect("write project.toml");
    fs::write(proj_dir.join("src/model/types.ko"), MODEL_TYPES_KO).expect("write types.ko");
    fs::write(proj_dir.join("src/api/ledger.ko"), API_LEDGER_KO).expect("write ledger.ko");

    // 1. Declarative static build via `--project ... --c-library`.
    let out_static = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
    ]);
    assert_eq!(
        out_static.status.code(),
        Some(0),
        "static declarative build failed:\n{}",
        String::from_utf8_lossy(&out_static.stderr)
    );

    let dist_dir = proj_dir.join("dist");
    let header_path = dist_dir.join("ledger_api.h");
    let pc_path = dist_dir.join("v05_ledger.pc");
    let archive_path = dist_dir.join("libv05_ledger.a");
    assert!(archive_path.is_file());
    assert!(header_path.is_file());
    assert!(pc_path.is_file());

    let header = fs::read_to_string(&header_path).expect("read header");
    for expected in [
        "#include <stdbool.h>",
        "#include <stddef.h>",
        "typedef struct Koven_Ledger Koven_Ledger;",
        "KOVEN_API void Ledger_free(Koven_Ledger *handle);",
        "KOVEN_API Koven_Ledger *ledger_create(double arg0);",
        "KOVEN_API double ledger_record(Koven_Ledger **arg0, const Entry *arg1);",
        "KOVEN_API int32_t ledger_tag_and_count(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, const Koven_Ledger *arg1, int32_t *out_val);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = tmp.path().join("host.c");
    fs::write(&host_c, C11_COMBINED_HOST).expect("write host.c");
    let c_static_exe = tmp.path().join("c_static");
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
            dist_dir.to_str().unwrap(),
        ])
        .arg(&host_c)
        .arg(&archive_path)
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
    let run_c_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(
        run_c_static.status.code(),
        Some(0),
        "C11 static failed:\n{}",
        String::from_utf8_lossy(&run_c_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v05_combined ok"
    );

    // 2. Shared build via CLI override `--lib-kind shared --out-dir ...`.
    let shared_dir = tmp.path().join("shared_dist");
    let out_shared = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
        "--lib-kind",
        "shared",
        "--out-dir",
        shared_dir.to_str().unwrap(),
    ]);
    assert_eq!(
        out_shared.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out_shared.stderr)
    );
    let shared_ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let shared_lib = shared_dir.join(format!("libv05_ledger.{shared_ext}"));
    assert!(shared_lib.is_file());

    let c_shared_exe = tmp.path().join("c_shared");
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
            shared_dir.to_str().unwrap(),
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(&shared_dir)
        .arg("-lv05_ledger")
        .arg(format!("-Wl,-rpath,{}", shared_dir.display()))
        .arg("-lm")
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(
        cc_shared.status.success(),
        "C11 shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v05_combined ok"
    );

    let host_cpp = tmp.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_COMBINED_HOST).expect("write host.cpp");
    let cpp_shared_exe = tmp.path().join("cpp_shared");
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
            shared_dir.to_str().unwrap(),
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(&shared_dir)
        .arg("-lv05_ledger")
        .arg(format!("-Wl,-rpath,{}", shared_dir.display()))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared");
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
        "cpp17_v05_combined ok"
    );

    // 3. Cross-language smoke test via Python ctypes if python3 is available.
    if let Ok(py_out) = Command::new("python3")
        .args(["-c", PYTHON_CTYPES_HOST, shared_lib.to_str().unwrap()])
        .output()
    {
        assert_eq!(
            py_out.status.code(),
            Some(0),
            "python ctypes smoke test failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&py_out.stdout),
            String::from_utf8_lossy(&py_out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&py_out.stdout).trim(),
            "python_ctypes_v05 ok"
        );
    }

    // 4. Verify shared-library exported symbol whitelist and absence of internal leaks.
    let nm_args: &[&str] = if cfg!(target_os = "macos") {
        &["-gU", "-j"]
    } else {
        &["-D", "--defined-only", "--format=posix"]
    };
    if let Ok(nm_out) = Command::new("nm").args(nm_args).arg(&shared_lib).output() {
        assert!(
            nm_out.status.success(),
            "nm failed for {}:\n{}",
            shared_lib.display(),
            String::from_utf8_lossy(&nm_out.stderr)
        );
        let stdout = String::from_utf8_lossy(&nm_out.stdout);
        let mut exported: Vec<String> = stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let raw = parts.next()?;
                if !cfg!(target_os = "macos") && parts.next() != Some("T") {
                    return None;
                }
                let no_ver = raw.split('@').next().unwrap_or(raw);
                let normalized = if cfg!(target_os = "macos") {
                    no_ver.strip_prefix('_').unwrap_or(no_ver)
                } else {
                    no_ver
                };
                (!normalized.is_empty()).then(|| normalized.to_owned())
            })
            .collect();
        exported.sort();
        exported.dedup();
        let expected = vec![
            "Ledger_free".to_owned(),
            "ledger_check_cb".to_owned(),
            "ledger_create".to_owned(),
            "ledger_filter_sum".to_owned(),
            "ledger_record".to_owned(),
            "ledger_tag_and_count".to_owned(),
            "ledger_total".to_owned(),
        ];
        assert_eq!(
            exported,
            expected,
            "unexpected exported symbol set from {}:\nraw nm:\n{stdout}",
            shared_lib.display()
        );
    }
}
