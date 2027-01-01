//! End-to-end CLI tests for C ABI v0.5 opaque resource handles:
//! - Emits `typedef struct Koven_T Koven_T;` and NULL-safe `void T_free(Koven_T *handle);`
//! - Maps borrowed `h: T` -> `const Koven_T *`, `inout h: T` -> `Koven_T **`,
//!   and owned return `T` -> `Koven_T *`
//! - Verifies C11 static/shared and C++17 shared hosts, `T_free(NULL)` no-op,
//!   1000-iteration create/mutate/free loop, and runtime null-guard aborts.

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
            "koven-c-lib-v05-handle-{prefix}-{}-{nanos}-{id}",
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

const HANDLE_KOVEN_SRC: &str = r#"
class Counter(var value: Int)

fun newCounter(init: Int): Counter {
    return Counter(init)
}

fun getCount(c: Counter): Int {
    return c.value
}

fun incCount(inout c: Counter, delta: Int) {
    c.value = c.value + delta
}
"#;

const C11_HANDLE_HOST: &str = r#"
#include "v05_handle.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_handle") == 0) {
        (void)c_get_count(NULL);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_inout_pp") == 0) {
        c_inc_count(NULL, 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_inout_handle") == 0) {
        Koven_Counter *h = NULL;
        c_inc_count(&h, 1);
        return 0;
    }

    // 1. NULL-safe free no-op
    Counter_free(NULL);

    // 2. Happy path: create, read, mutate via inout double-pointer, read, free
    Koven_Counter *c = c_new_counter(10);
    if (c == NULL) {
        fprintf(stderr, "newCounter returned NULL\n");
        return 1;
    }
    if (c_get_count(c) != 10) {
        fprintf(stderr, "initial count mismatch: %d\n", c_get_count(c));
        Counter_free(c);
        return 2;
    }
    c_inc_count(&c, 5);
    c_inc_count(&c, -3);
    if (c_get_count(c) != 12) {
        fprintf(stderr, "updated count mismatch: %d\n", c_get_count(c));
        Counter_free(c);
        return 3;
    }
    Counter_free(c);

    // 3. 1000-iteration create / mutate / read / free loop
    for (int i = 0; i < 1000; i++) {
        Koven_Counter *tmp = c_new_counter(i);
        c_inc_count(&tmp, 7);
        if (c_get_count(tmp) != i + 7) {
            fprintf(stderr, "loop mismatch at %d: %d\n", i, c_get_count(tmp));
            Counter_free(tmp);
            return 4;
        }
        Counter_free(tmp);
    }

    printf("c11_v05_handle ok\n");
    return 0;
}
"#;

const CPP17_HANDLE_HOST: &str = r#"
#include "v05_handle.h"
#include <cstdint>
#include <iostream>

int main() {
    Counter_free(nullptr);
    Koven_Counter *c = c_new_counter(40);
    if (c == nullptr) {
        return 1;
    }
    c_inc_count(&c, 2);
    int32_t v = c_get_count(c);
    Counter_free(c);
    if (v != 42) {
        return 2;
    }
    std::cout << "cpp17_v05_handle ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v05_opaque_handle_and_enforces_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_handle.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, HANDLE_KOVEN_SRC).expect("write v05_handle.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_handle",
            "--out-dir",
            dist_str,
            "--export",
            "newCounter:c_new_counter",
            "--export",
            "getCount:c_get_count",
            "--export",
            "incCount:c_inc_count",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 handle build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_handle.h")).expect("read header");
    assert!(
        header.contains("typedef struct Koven_Counter Koven_Counter;"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API void Counter_free(Koven_Counter *handle);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API Koven_Counter *c_new_counter(int32_t arg0);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API int32_t c_get_count(const Koven_Counter *arg0);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API void c_inc_count(Koven_Counter **arg0, int32_t arg1);"),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HANDLE_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_handle.a"))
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
        "c11_v05_handle ok"
    );

    for (probe, expected_msg) in [
        ("null_handle", "null handle passed to C ABI parameter"),
        (
            "null_inout_pp",
            "null inout handle pointer passed to C ABI parameter",
        ),
        (
            "null_inout_handle",
            "null inout handle passed to C ABI parameter",
        ),
    ] {
        let abort_out = Command::new(&c_static_exe)
            .arg(probe)
            .output()
            .expect("run abort probe");
        assert!(!abort_out.status.success(), "expected abort for {probe}");
        let stderr = String::from_utf8_lossy(&abort_out.stderr);
        assert!(
            stderr.contains(expected_msg),
            "probe `{probe}` expected `{expected_msg}`, got:\n{stderr}"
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
        .arg("-lv05_handle")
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
        "c11_v05_handle ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HANDLE_HOST).expect("write host.cpp");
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
        .arg("-lv05_handle")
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
        "cpp17_v05_handle ok"
    );
}
