//! End-to-end CLI tests for C ABI v0.4 read-only `Char` sequence views (`List<Char>` / `Array<Char>`):
//! - Maps shared-loan `List<Char>` / `Array<Char>` to `(const uint32_t *argN_ptr, size_t argN_len)`
//! - Validates Unicode scalar values element-wise at wrapper entry (`<= 0x10FFFF`, excluding
//!   surrogates `0xD800..=0xDFFF`) in addition to null, length overflow, and 4-byte alignment checks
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
            "koven-c-lib-v04-char-slice-{prefix}-{}-{nanos}-{id}",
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

const CHAR_SLICE_KOVEN_SRC: &str = r#"
fun countNonSpaceList(chars: List<Char>): Int {
    var count = 0
    var i = 0
    while (i < chars.size) {
        if (chars[i] > ' ') {
            count = count + 1
        }
        i = i + 1
    }
    return count
}

fun countAsciiUpperArray(chars: Array<Char>): Int {
    var count = 0
    var i = 0
    while (i < chars.size) {
        val c = chars[i]
        if (c >= 'A' && c <= 'Z') {
            count = count + 1
        }
        i = i + 1
    }
    return count
}
"#;

const C11_CHAR_SLICE_HOST: &str = r#"
#include "v04_char_slice.h"
#include <stdalign.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "null_nonzero") == 0) {
            (void)c_sum_list(NULL, 1);
            return 0;
        }
        if (strcmp(argv[1], "misaligned") == 0) {
            alignas(4) unsigned char buf[16];
            memset(buf, 0, sizeof(buf));
            const uint32_t *bad = (const uint32_t *)(buf + 1);
            (void)c_sum_list(bad, 1);
            return 0;
        }
        if (strcmp(argv[1], "surrogate") == 0) {
            uint32_t bad[2] = { 0x41u, 0xD800u };
            (void)c_sum_list(bad, 2);
            return 0;
        }
        if (strcmp(argv[1], "above_max") == 0) {
            uint32_t bad[2] = { 0x41u, 0x110000u };
            (void)c_sum_array(bad, 2);
            return 0;
        }
    }

    uint32_t sample[4] = { 0x41u, 0x20u, 0x4E2Du, 0x1F600u };
    int32_t got_list = c_sum_list(sample, 4);
    if (got_list != 3) {
        fprintf(stderr, "count_non_space mismatch: %d != 3\n", got_list);
        return 1;
    }
    uint32_t upper_sample[5] = { 'A', 'z', 'K', 0x1F680u, 'Z' };
    int32_t got_array = c_sum_array(upper_sample, 5);
    if (got_array != 3) {
        fprintf(stderr, "count_ascii_upper mismatch: %d != 3\n", got_array);
        return 2;
    }
    if (c_sum_list(NULL, 0) != 0 || c_sum_array(NULL, 0) != 0) {
        fprintf(stderr, "empty char slice mismatch\n");
        return 3;
    }

    printf("c11_v04_char_slice ok\n");
    return 0;
}
"#;

const CPP17_CHAR_SLICE_HOST: &str = r#"
#include "v04_char_slice.h"
#include <array>
#include <iostream>

int main() {
    std::array<uint32_t, 3> sample{ 0x42u, 0x20u, 0x1F680u };
    if (c_sum_list(sample.data(), sample.size()) != 2) {
        return 1;
    }
    if (c_sum_array(sample.data(), sample.size()) != 1) {
        return 2;
    }
    if (c_sum_list(nullptr, 0) != 0) {
        return 3;
    }
    std::cout << "cpp17_v04_char_slice ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_char_slice_views_and_validates_unicode() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_char_slice.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CHAR_SLICE_KOVEN_SRC).expect("write v04_char_slice.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_char_slice",
            "--out-dir",
            dist_str,
            "--export",
            "countNonSpaceList:c_sum_list",
            "--export",
            "countAsciiUpperArray:c_sum_array",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 char slice build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_char_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    for expected in [
        "KOVEN_API int32_t c_sum_list(const uint32_t *arg0_ptr, size_t arg0_len);",
        "KOVEN_API int32_t c_sum_array(const uint32_t *arg0_ptr, size_t arg0_len);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CHAR_SLICE_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_char_slice.a"))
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
        "c11_v04_char_slice ok"
    );

    for (mode, expected_msg) in [
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI sequence parameter",
        ),
        (
            "misaligned",
            "misaligned pointer passed to C ABI sequence parameter",
        ),
        (
            "surrogate",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "above_max",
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
        .arg("-lv04_char_slice")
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
        "c11_v04_char_slice ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_CHAR_SLICE_HOST).expect("write host.cpp");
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
        .arg("-lv04_char_slice")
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
        "cpp17_v04_char_slice ok"
    );
}
