//! End-to-end CLI tests for C ABI v0.5 read-only synchronous borrowed callbacks:
//! - Maps borrowed `f: (T...) -> R` -> `(R (*argN_fn)(T..., void *user_data), void *argN_data)`
//! - Bridges Koven's `CallableView` `{ code, env }` via an internal LLVM trampoline
//! - Verifies C11 static/shared and C++17 shared hosts, `user_data` forwarding,
//!   1000-iteration loop, and runtime null-callback abort probe.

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
            "koven-c-lib-v05-callback-{prefix}-{}-{nanos}-{id}",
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

const CALLBACK_KOVEN_SRC: &str = r#"
fun applyInt(x: Int, f: (Int) -> Int): Int {
    return f(x)
}

fun checkPred(x: Int, pred: (Int) -> Boolean): Boolean {
    return pred(x)
}

fun callUnit(x: Int, cb: (Int) -> Unit) {
    cb(x)
}
"#;

const C11_CALLBACK_HOST: &str = r#"
#include "v05_callback.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t mul_add(int32_t x, void *user_data) {
    int32_t *params = (int32_t *)user_data;
    return x * params[0] + params[1];
}

static bool greater_than(int32_t x, void *user_data) {
    int32_t threshold = *(const int32_t *)user_data;
    return x > threshold;
}

static void record_sum(int32_t x, void *user_data) {
    int32_t *acc = (int32_t *)user_data;
    *acc += x;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_cb") == 0) {
        (void)c_apply_int(5, NULL, NULL);
        return 0;
    }

    // 1. Int -> Int callback with user_data
    int32_t params[2] = { 3, 7 };
    int32_t res = c_apply_int(10, mul_add, params);
    if (res != 37) {
        fprintf(stderr, "apply_int mismatch: %d\n", res);
        return 1;
    }

    // 2. Int -> Boolean callback with user_data
    int32_t threshold = 10;
    if (!c_check_pred(15, greater_than, &threshold)) {
        fprintf(stderr, "check_pred(15 > 10) expected true\n");
        return 2;
    }
    if (c_check_pred(5, greater_than, &threshold)) {
        fprintf(stderr, "check_pred(5 > 10) expected false\n");
        return 3;
    }

    // 3. Int -> Unit callback mutating caller state via user_data
    int32_t acc = 0;
    for (int32_t i = 1; i <= 1000; i++) {
        c_call_unit(i, record_sum, &acc);
    }
    if (acc != 500500) {
        fprintf(stderr, "call_unit acc mismatch: %d\n", acc);
        return 4;
    }

    printf("c11_v05_callback ok\n");
    return 0;
}
"#;

const CPP17_CALLBACK_HOST: &str = r#"
#include "v05_callback.h"
#include <cstdint>
#include <iostream>

int main() {
    int32_t factor = 4;
    auto fn = [](int32_t x, void *user_data) -> int32_t {
        return x * (*static_cast<int32_t *>(user_data));
    };
    if (c_apply_int(11, fn, &factor) != 44) {
        return 1;
    }
    int32_t acc = 2;
    auto add_fn = [](int32_t x, void *user_data) {
        *static_cast<int32_t *>(user_data) += x;
    };
    c_call_unit(40, add_fn, &acc);
    if (acc != 42) {
        return 2;
    }
    std::cout << "cpp17_v05_callback ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v05_readonly_callback_and_enforces_null_guard() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_callback.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CALLBACK_KOVEN_SRC).expect("write v05_callback.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_callback",
            "--out-dir",
            dist_str,
            "--export",
            "applyInt:c_apply_int",
            "--export",
            "checkPred:c_check_pred",
            "--export",
            "callUnit:c_call_unit",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 callback build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_callback.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_apply_int(int32_t arg0, int32_t (*arg1_fn)(int32_t, void *user_data), void *arg1_data);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API bool c_check_pred(int32_t arg0, bool (*arg1_fn)(int32_t, void *user_data), void *arg1_data);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API void c_call_unit(int32_t arg0, void (*arg1_fn)(int32_t, void *user_data), void *arg1_data);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CALLBACK_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_callback.a"))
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
        "C11 static failed:\n{}",
        String::from_utf8_lossy(&run_c_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v05_callback ok"
    );

    let abort_out = Command::new(&c_static_exe)
        .arg("null_cb")
        .output()
        .expect("run null_cb abort probe");
    assert!(!abort_out.status.success(), "expected abort for null_cb");
    let stderr = String::from_utf8_lossy(&abort_out.stderr);
    assert!(
        stderr.contains("null callback function pointer passed to C ABI parameter"),
        "unexpected stderr:\n{stderr}"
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
        .arg("-lv05_callback")
        .arg(format!("-Wl,-rpath,{dist_str}"))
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
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v05_callback ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_CALLBACK_HOST).expect("write host.cpp");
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
        .arg("-lv05_callback")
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
        "cpp17_v05_callback ok"
    );
}
