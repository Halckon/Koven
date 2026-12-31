//! End-to-end CLI tests for C ABI v0.4 read-only `Boolean` sequence views (`List<Boolean>` / `Array<Boolean>`):
//! - Maps shared-loan `List<Boolean>` / `Array<Boolean>` to `(const bool *argN_ptr, size_t argN_len)`
//! - Validates every element byte is `0` or `1` (`byte > 1` triggers runtime `abort()`) in a zero-copy
//!   pure-SSA loop alongside null-with-nonzero-len and overflow guards
//! - Verifies C11 static/shared and C++17 shared host consumption plus `abort()` probes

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
            "koven-c-lib-v04-bool-slice-{prefix}-{}-{nanos}-{id}",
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

const BOOL_SLICE_KOVEN_SRC: &str = r#"
fun countTrueList(flags: List<Boolean>): Int {
    var count = 0
    var i = 0
    while (i < flags.size) {
        if (flags[i]) {
            count = count + 1
        }
        i = i + 1
    }
    return count
}

fun countFalseArray(flags: Array<Boolean>): Int {
    var count = 0
    var i = 0
    while (i < flags.size) {
        if (!flags[i]) {
            count = count + 1
        }
        i = i + 1
    }
    return count
}
"#;

const C11_BOOL_SLICE_HOST: &str = r#"
#include "v04_bool_slice.h"
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "null_nonzero") == 0) {
            (void)count_true_list(NULL, 1);
            return 0;
        }
        if (strcmp(argv[1], "dirty_byte") == 0) {
            unsigned char bad[3] = { 0u, 2u, 1u };
            (void)count_true_list((const bool *)bad, 3);
            return 0;
        }
        if (strcmp(argv[1], "dirty_ff") == 0) {
            unsigned char bad[2] = { 1u, 0xFFu };
            (void)count_false_array((const bool *)bad, 2);
            return 0;
        }
    }

    bool flags[5] = { true, false, true, true, false };
    if (count_true_list(flags, 5) != 3) return 1;
    if (count_false_array(flags, 5) != 2) return 2;
    if (count_true_list(NULL, 0) != 0 || count_false_array(NULL, 0) != 0) return 3;

    printf("c11_v04_bool_slice ok\n");
    return 0;
}
"#;

const CPP17_BOOL_SLICE_HOST: &str = r#"
#include "v04_bool_slice.h"
#include <array>
#include <iostream>

int main() {
    std::array<bool, 4> flags{ false, true, false, true };
    if (count_true_list(flags.data(), flags.size()) != 2) return 1;
    if (count_false_array(flags.data(), flags.size()) != 2) return 2;
    if (count_true_list(nullptr, 0) != 0) return 3;
    std::cout << "cpp17_v04_bool_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_bool_slice_views_and_validates_bytes() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_bool_slice.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, BOOL_SLICE_KOVEN_SRC).expect("write v04_bool_slice.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_bool_slice",
            "--out-dir",
            dist_str,
            "--export",
            "countTrueList:count_true_list",
            "--export",
            "countFalseArray:count_false_array",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 bool slice build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_bool_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "/* Contract: arg0 aligned bool slice (NULL+0 allowed; bytes must be 0/1) */"
        ),
        "{header}"
    );
    for expected in [
        "KOVEN_API int32_t count_true_list(const bool *arg0_ptr, size_t arg0_len);",
        "KOVEN_API int32_t count_false_array(const bool *arg0_ptr, size_t arg0_len);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_BOOL_SLICE_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_bool_slice.a"))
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
    assert_eq!(run_c_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v04_bool_slice ok"
    );

    for (mode, expected_msg) in [
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI sequence parameter",
        ),
        (
            "dirty_byte",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "dirty_ff",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
    ] {
        let abort_out = Command::new(&c_static_exe)
            .arg(mode)
            .output()
            .expect("run abort probe");
        assert!(!abort_out.status.success(), "expected abort for `{mode}`");
        assert!(
            String::from_utf8_lossy(&abort_out.stderr).contains(expected_msg),
            "unexpected stderr for `{mode}`: {}",
            String::from_utf8_lossy(&abort_out.stderr)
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
        .arg("-lv04_bool_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared host");
    assert!(cc_shared.status.success());
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v04_bool_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_BOOL_SLICE_HOST).expect("write host.cpp");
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
        .arg("-lv04_bool_slice")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared host");
    assert!(cxx_shared.status.success());
    let run_cpp = Command::new(&cpp_shared_exe)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v04_bool_slice ok"
    );
}
