//! End-to-end CLI tests for C ABI v0.4 read-only POD `value class` sequence views containing
//! `Boolean` (and mixed `Boolean` + `Char`) fields:
//! - Maps shared-loan `List<FlagEntry>` and `Array<MixedEntry>` to `(const S *argN_ptr, size_t argN_len)`
//! - Zero-copy pure-SSA loop validates every `Boolean` byte is strictly `0` or `1` (unsigned `> 1` aborts)
//!   and every `Char` field is a valid Unicode scalar value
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
            "koven-c-lib-v04-pod-bool-slice-{prefix}-{}-{nanos}-{id}",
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

const POD_BOOL_SLICE_KOVEN_SRC: &str = r#"
value class FlagEntry(val weight: Int, val active: Boolean)
value class MixedEntry(val code: Char, val enabled: Boolean)

fun sumActiveWeights(entries: List<FlagEntry>): Int {
    var total = 0
    var i = 0
    while (i < entries.size) {
        if (entries[i].active) {
            total = total + entries[i].weight
        }
        i = i + 1
    }
    return total
}

fun countEnabledUpper(entries: Array<MixedEntry>): Int {
    var total = 0
    var i = 0
    while (i < entries.size) {
        if (entries[i].enabled && entries[i].code >= 'A' && entries[i].code <= 'Z') {
            total = total + 1
        }
        i = i + 1
    }
    return total
}
"#;

const C11_POD_BOOL_SLICE_HOST: &str = r#"
#include "v04_pod_bool_slice.h"
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "null_nonzero") == 0) {
            (void)sum_active_weights(NULL, 1);
            return 0;
        }
        if (strcmp(argv[1], "dirty_bool") == 0) {
            FlagEntry e = { 10, false };
            unsigned char *bytes = (unsigned char *)&e;
            bytes[offsetof(FlagEntry, active)] = 2u;
            (void)sum_active_weights(&e, 1);
            return 0;
        }
        if (strcmp(argv[1], "dirty_mixed_bool") == 0) {
            MixedEntry m = { (uint32_t)'A', false };
            unsigned char *bytes = (unsigned char *)&m;
            bytes[offsetof(MixedEntry, enabled)] = 0xFFu;
            (void)sum_enabled_codes(&m, 1);
            return 0;
        }
        if (strcmp(argv[1], "bad_char") == 0) {
            MixedEntry m = { 0xD800u, true };
            (void)sum_enabled_codes(&m, 1);
            return 0;
        }
    }

    FlagEntry flags[3] = { { 10, true }, { 25, false }, { 7, true } };
    if (sum_active_weights(flags, 3) != 17) return 1;
    if (sum_active_weights(NULL, 0) != 0) return 2;

    MixedEntry mixed[3] = { { (uint32_t)'A', true }, { (uint32_t)'Z', false }, { (uint32_t)'B', true } };
    if (sum_enabled_codes(mixed, 3) != 2) return 3;
    if (sum_enabled_codes(NULL, 0) != 0) return 4;

    printf("c11_v04_pod_bool_slice ok\n");
    return 0;
}
"#;

const CPP17_POD_BOOL_SLICE_HOST: &str = r#"
#include "v04_pod_bool_slice.h"
#include <array>
#include <iostream>

int main() {
    std::array<FlagEntry, 2> flags{ FlagEntry{ 4, false }, FlagEntry{ 9, true } };
    if (sum_active_weights(flags.data(), flags.size()) != 9) return 1;
    if (sum_active_weights(nullptr, 0) != 0) return 2;

    std::array<MixedEntry, 2> mixed{ MixedEntry{ 'C', true }, MixedEntry{ 'D', false } };
    if (sum_enabled_codes(mixed.data(), mixed.size()) != 1) return 3;
    std::cout << "cpp17_v04_pod_bool_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_pod_bool_and_mixed_slice_views() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_pod_bool_slice.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, POD_BOOL_SLICE_KOVEN_SRC).expect("write v04_pod_bool_slice.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_pod_bool_slice",
            "--out-dir",
            dist_str,
            "--export",
            "sumActiveWeights:sum_active_weights",
            "--export",
            "countEnabledUpper:sum_enabled_codes",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 pod bool slice build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_pod_bool_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "/* Contract: arg0 aligned FlagEntry slice (NULL+0 allowed, bool bytes must be 0/1) */"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "/* Contract: arg0 aligned MixedEntry slice (NULL+0 allowed, Unicode, bool bytes must be 0/1) */"
        ),
        "{header}"
    );
    for expected in [
        "KOVEN_API int32_t sum_active_weights(const FlagEntry *arg0_ptr, size_t arg0_len);",
        "KOVEN_API int32_t sum_enabled_codes(const MixedEntry *arg0_ptr, size_t arg0_len);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_POD_BOOL_SLICE_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_pod_bool_slice.a"))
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
        "c11_v04_pod_bool_slice ok"
    );

    for (mode, expected_msg) in [
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI sequence parameter",
        ),
        (
            "dirty_bool",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "dirty_mixed_bool",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "bad_char",
            "invalid Unicode scalar value passed to C ABI Char parameter",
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
        .arg("-lv04_pod_bool_slice")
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
        "c11_v04_pod_bool_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_POD_BOOL_SLICE_HOST).expect("write host.cpp");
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
        .arg("-lv04_pod_bool_slice")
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
        "cpp17_v04_pod_bool_slice ok"
    );
}
