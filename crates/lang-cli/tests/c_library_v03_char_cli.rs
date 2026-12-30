//! End-to-end CLI tests for C ABI v0.3 Step 1: `Char` scalar export (`uint32_t`),
//! `inout Char` (`uint32_t *` with isolated entry slots), and runtime Unicode scalar validation.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "koven-c-lib-v03-char-{tag}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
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

const CHAR_LIB_SOURCE: &str = r#"
fun idChar(c: Char): Char = c

fun isAsciiUpper(c: Char): Boolean = c >= 'A' && c <= 'Z'

fun formatChar(c: Char): String = "[${c}]"

fun replaceChar(inout dst: Char, next: Char): Char {
    val old = dst
    dst = next
    return old
}

fun aliasChars(inout a: Char, inout b: Char): Char {
    a = 'X'
    val seenB = b
    b = 'Z'
    return seenB
}
"#;

const C11_CHAR_HOST: &str = r#"
#include "v03_char.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int check_normal(void) {
    const uint32_t valid[] = {
        0x0000u,   /* NUL */
        0x0041u,   /* 'A' */
        0x754Cu,   /* '界' */
        0xD7FFu,   /* just below surrogate range */
        0xE000u,   /* just above surrogate range */
        0x1F600u,  /* '😀' */
        0x10FFFFu  /* max Unicode scalar */
    };
    for (size_t i = 0; i < sizeof(valid) / sizeof(valid[0]); ++i) {
        if (v03_id_char(valid[i]) != valid[i]) {
            fprintf(stderr, "FAIL id_char 0x%X\n", (unsigned)valid[i]);
            return 1;
        }
    }
    if (!v03_is_ascii_upper('K') || v03_is_ascii_upper('k') || v03_is_ascii_upper(0x754Cu)) {
        fprintf(stderr, "FAIL is_ascii_upper\n");
        return 1;
    }

    uint8_t buf[16];
    size_t len = 0;
    if (v03_format_char(0x1F600u, buf, sizeof(buf), &len) != 0) {
        fprintf(stderr, "FAIL format_char rc\n");
        return 1;
    }
    const uint8_t want[] = { '[', 0xF0, 0x9F, 0x98, 0x80, ']' };
    if (len != sizeof(want) || memcmp(buf, want, sizeof(want)) != 0) {
        fprintf(stderr, "FAIL format_char bytes len=%zu\n", len);
        return 1;
    }

    uint32_t ch = 0x754Cu;
    uint32_t prev = v03_replace_char(&ch, 0x1F600u);
    if (prev != 0x754Cu || ch != 0x1F600u) {
        fprintf(stderr, "FAIL replace_char prev=0x%X ch=0x%X\n", (unsigned)prev, (unsigned)ch);
        return 1;
    }

    /* Aliased inout Char pointers: isolated entry slots + left-to-right writeback. */
    uint32_t aliased = 'A';
    uint32_t seen = v03_alias_chars(&aliased, &aliased);
    if (seen != 'A' || aliased != 'Z') {
        fprintf(stderr, "FAIL alias_chars seen=0x%X aliased=0x%X\n", (unsigned)seen, (unsigned)aliased);
        return 1;
    }

    printf("c11_v03_char ok\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "val_surrogate_lo") == 0) {
        (void)v03_id_char(0xD800u);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "val_surrogate_hi") == 0) {
        (void)v03_id_char(0xDFFFu);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "val_above_max") == 0) {
        (void)v03_id_char(0x110000u);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "val_u32_max") == 0) {
        (void)v03_id_char(0xFFFFFFFFu);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "inout_surrogate") == 0) {
        uint32_t bad = 0xD800u;
        (void)v03_replace_char(&bad, 'A');
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "inout_above_max") == 0) {
        uint32_t bad = 0x110000u;
        (void)v03_replace_char(&bad, 'A');
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "inout_null") == 0) {
        (void)v03_replace_char(NULL, 'A');
        return 0;
    }
    return check_normal();
}
"#;

const CPP17_CHAR_HOST: &str = r#"
#include "v03_char.h"
#include <cstdint>
#include <iostream>

int main() {
    if (v03_id_char(0x754Cu) != 0x754Cu) return 1;
    uint32_t c = 'A';
    if (v03_replace_char(&c, 'B') != 'A' || c != 'B') return 2;
    std::cout << "cpp17_v03_char ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v03_char_scalar_and_enforces_unicode_scalar_aborts() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v03_char.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CHAR_LIB_SOURCE).expect("write v03_char.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();
    let exports = [
        "idChar:v03_id_char",
        "isAsciiUpper:v03_is_ascii_upper",
        "formatChar:v03_format_char",
        "replaceChar:v03_replace_char",
        "aliasChars:v03_alias_chars",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v03_char",
            "--out-dir",
            dist_str,
        ];
        for spec in &exports {
            args.push("--export");
            args.push(spec);
        }
        let out = run_kovenc(&args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.3 Char build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v03_char.h")).expect("read v03_char.h");
    for expected in [
        "KOVEN_API uint32_t v03_id_char(uint32_t arg0);",
        "KOVEN_API bool v03_is_ascii_upper(uint32_t arg0);",
        "KOVEN_API int32_t v03_format_char(uint32_t arg0, uint8_t *out_ptr, size_t out_cap, size_t *out_len);",
        "KOVEN_API uint32_t v03_replace_char(uint32_t *arg0, uint32_t arg1);",
        "KOVEN_API uint32_t v03_alias_chars(uint32_t *arg0, uint32_t *arg1);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CHAR_HOST).expect("write host.c");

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
        .arg(dist.join("libv03_char.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static compile failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&c_static_exe).output().expect("run static");
    assert_eq!(
        run_static.status.code(),
        Some(0),
        "C11 static run failed:\n{}",
        String::from_utf8_lossy(&run_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v03_char ok"
    );

    // Runtime Unicode scalar value & null pointer boundary aborts.
    for (mode, expected_msg) in [
        (
            "val_surrogate_lo",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "val_surrogate_hi",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "val_above_max",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "val_u32_max",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "inout_surrogate",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "inout_above_max",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        ("inout_null", "null pointer passed to C ABI inout parameter"),
    ] {
        let abort_run = Command::new(&c_static_exe)
            .arg(mode)
            .output()
            .expect("run abort check");
        assert!(
            !abort_run.status.success(),
            "expected abort for {mode}, got {:?}",
            abort_run.status
        );
        let stderr = String::from_utf8_lossy(&abort_run.stderr);
        assert!(
            stderr.contains(expected_msg),
            "mode={mode}, expected `{expected_msg}`, got:\n{stderr}"
        );
    }

    // Shared library C11 + C++17 verification.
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
        .arg("-lv03_char")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(
        cc_shared.status.success(),
        "C11 shared compile failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&c_shared_exe).output().expect("run shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c11_v03_char ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_CHAR_HOST).expect("write host.cpp");
    let cpp_exe = dir.path().join("cpp_shared");
    let cxx = Command::new("c++")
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
        .arg("-lv03_char")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_exe)
        .output()
        .expect("compile C++17 shared");
    assert!(
        cxx.status.success(),
        "C++17 shared compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&cpp_exe).output().expect("run C++17");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v03_char ok"
    );
}
