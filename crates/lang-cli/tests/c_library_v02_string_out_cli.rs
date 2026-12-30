//! End-to-end CLI tests for C ABI v0.2 fixed-buffer `String` return values:
//! static & shared builds, C11/C++17 host roundtrip, two-phase probe (`NULL, 0`),
//! exact-fit / oversized / too-small buffer handling, heap-allocated string drop,
//! multi-byte UTF-8 & embedded NUL, mixed `StringView + inout -> String`,
//! and deterministic runtime abort checks on invalid output pointers.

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
            "koven-c-lib-v02-strout-{prefix}-{}-{nanos}-{id}",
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

const STRING_OUT_SOURCE: &str = r#"
import koven.text.byteLength

fun greeting(): String = "hello, koven!"

fun emptyText(): String = ""

fun utf8Greeting(): String = "你好🌍"

fun joinGreeting(prefix: String, name: String): String = prefix + ", " + name + "!"

fun echoAndBump(s: String, inout counter: Int): String {
    counter = counter + s.byteLength()
    return "[" + s + "]"
}
"#;

const C11_HOST: &str = r#"
#include "v02_strout.h"
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void check_eq_i32(const char *label, int32_t got, int32_t want) {
    if (got != want) {
        fprintf(stderr, "FAIL %s: got=%d want=%d\n", label, (int)got, (int)want);
        exit(1);
    }
}

static void check_eq_size(const char *label, size_t got, size_t want) {
    if (got != want) {
        fprintf(stderr, "FAIL %s: got=%zu want=%zu\n", label, got, want);
        exit(1);
    }
}

static void check_bytes(const char *label, const uint8_t *got, size_t got_len, const char *want, size_t want_len) {
    check_eq_size(label, got_len, want_len);
    if (want_len > 0 && memcmp(got, want, want_len) != 0) {
        fprintf(stderr, "FAIL %s: byte content mismatch\n", label);
        exit(1);
    }
}

int main(int argc, char **argv) {
    if (argc == 2) {
        uint8_t small_buf[8];
        size_t len = 0;
        if (strcmp(argv[1], "null_out_len") == 0) {
            (void)c_greeting(small_buf, sizeof(small_buf), NULL);
            return 0;
        }
        if (strcmp(argv[1], "null_out_ptr_nonzero_cap") == 0) {
            (void)c_greeting(NULL, 16, &len);
            return 0;
        }
        fprintf(stderr, "unknown mode: %s\n", argv[1]);
        return 2;
    }

    /* 1. Static literal: oversized, exact-fit, too-small, and two-phase probe */
    {
        const char *want = "hello, koven!";
        const size_t want_len = strlen(want);

        /* Two-phase probe with NULL + 0 */
        size_t needed = 999;
        check_eq_i32("probe status", c_greeting(NULL, 0, &needed), 1);
        check_eq_size("probe needed", needed, want_len);

        /* Too-small buffer must not overwrite buffer bytes */
        uint8_t tiny[5] = { 0xAA, 0xBB, 0xCC, 0xDD, 0xEE };
        size_t out_len = 0;
        check_eq_i32("too_small status", c_greeting(tiny, sizeof(tiny), &out_len), 1);
        check_eq_size("too_small len", out_len, want_len);
        if (tiny[0] != 0xAA || tiny[4] != 0xEE) {
            fprintf(stderr, "FAIL too_small modified caller buffer\n");
            return 1;
        }

        /* Exact-fit with trailing canary */
        uint8_t exact[14];
        memset(exact, 0xCC, sizeof(exact));
        out_len = 0;
        check_eq_i32("exact status", c_greeting(exact, want_len, &out_len), 0);
        check_bytes("exact bytes", exact, out_len, want, want_len);
        if (exact[want_len] != 0xCC) {
            fprintf(stderr, "FAIL exact overwrote canary byte\n");
            return 1;
        }

        /* Oversized buffer with canary */
        uint8_t big[64];
        memset(big, 0x55, sizeof(big));
        out_len = 0;
        check_eq_i32("oversized status", c_greeting(big, sizeof(big), &out_len), 0);
        check_bytes("oversized bytes", big, out_len, want, want_len);
        if (big[want_len] != 0x55) {
            fprintf(stderr, "FAIL oversized overwrote trailing byte\n");
            return 1;
        }
    }

    /* 2. Empty string with NULL+0 and non-NULL buffer */
    {
        size_t out_len = 42;
        check_eq_i32("empty null+0", c_empty(NULL, 0, &out_len), 0);
        check_eq_size("empty null+0 len", out_len, 0);

        uint8_t buf[4] = { 0x11, 0x22, 0x33, 0x44 };
        out_len = 77;
        check_eq_i32("empty buf", c_empty(buf, sizeof(buf), &out_len), 0);
        check_eq_size("empty buf len", out_len, 0);
        if (buf[0] != 0x11) {
            fprintf(stderr, "FAIL empty touched buf[0]\n");
            return 1;
        }
    }

    /* 3. Multi-byte UTF-8 static literal */
    {
        const uint8_t want[] = { 0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD, 0xF0, 0x9F, 0x8C, 0x8D };
        uint8_t buf[16];
        size_t out_len = 0;
        check_eq_i32("utf8 status", c_utf8(buf, sizeof(buf), &out_len), 0);
        check_bytes("utf8 bytes", buf, out_len, (const char *)want, sizeof(want));
    }

    /* 4. Heap-allocated String concatenation + automatic drop across many iterations */
    {
        const uint8_t prefix[] = "Hi";
        const uint8_t name[] = "Koven";
        const char *want = "Hi, Koven!";
        uint8_t buf[32];
        for (int i = 0; i < 2000; ++i) {
            size_t out_len = 0;
            check_eq_i32("join ok", c_join(prefix, 2, name, 5, buf, sizeof(buf), &out_len), 0);
            check_bytes("join bytes", buf, out_len, want, strlen(want));

            /* Also exercise drop on too-small path */
            size_t needed = 0;
            check_eq_i32("join probe", c_join(prefix, 2, name, 5, NULL, 0, &needed), 1);
            check_eq_size("join probe len", needed, strlen(want));
        }
    }

    /* 5. Embedded NUL roundtrip + mixed StringView + inout Int -> StringBuffer */
    {
        const uint8_t embedded[] = { 'a', 0, 'b' };
        const uint8_t want[] = { '[', 'a', 0, 'b', ']' };
        int32_t counter = 10;
        uint8_t buf[16];
        size_t out_len = 0;
        check_eq_i32("echo_bump", c_echo_bump(embedded, sizeof(embedded), &counter, buf, sizeof(buf), &out_len), 0);
        check_eq_i32("counter bumped", counter, 13);
        check_bytes("embedded nul bytes", buf, out_len, (const char *)want, sizeof(want));
    }

    printf("v02_strout_c11 ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v02_strout.h"
#include <cstdint>
#include <iostream>
#include <string>
#include <string_view>

static std::string call_join(std::string_view a, std::string_view b) {
    size_t needed = 0;
    int32_t rc = c_join(
        reinterpret_cast<const uint8_t *>(a.data()), a.size(),
        reinterpret_cast<const uint8_t *>(b.data()), b.size(),
        nullptr, 0, &needed
    );
    if (rc != 1) {
        std::cerr << "expected probe rc=1, got " << rc << "\n";
        std::exit(1);
    }
    std::string out(needed, '\0');
    size_t written = 0;
    rc = c_join(
        reinterpret_cast<const uint8_t *>(a.data()), a.size(),
        reinterpret_cast<const uint8_t *>(b.data()), b.size(),
        reinterpret_cast<uint8_t *>(out.data()), out.size(), &written
    );
    if (rc != 0 || written != needed) {
        std::cerr << "expected rc=0 written=" << needed << ", got rc=" << rc << " written=" << written << "\n";
        std::exit(1);
    }
    return out;
}

int main() {
    std::string msg = call_join("Hello", "C++17");
    if (msg != "Hello, C++17!") {
        std::cerr << "unexpected msg: " << msg << "\n";
        return 1;
    }
    std::cout << "v02_strout_cpp17 ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v02_string_buffer_return_and_enforces_pointer_aborts() {
    let dir = TempDir::create("e2e");
    let source = dir.path().join("strout_lib.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, STRING_OUT_SOURCE).expect("write strout_lib.ko");
    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let exports = [
        "--export",
        "greeting:c_greeting",
        "--export",
        "emptyText:c_empty",
        "--export",
        "utf8Greeting:c_utf8",
        "--export",
        "joinGreeting:c_join",
        "--export",
        "echoAndBump:c_echo_bump",
    ];

    for kind in ["static", "shared"] {
        let mut args = vec![
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v02_strout",
            "--out-dir",
            dist_str,
        ];
        args.extend_from_slice(&exports);
        let built = run_kovenc(&args);
        assert_eq!(
            built.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v02_strout.h")).expect("read v02_strout.h");
    assert!(header.contains("#include <stdint.h>\n#include <stddef.h>\n"));
    assert!(header.contains(
        "KOVEN_API int32_t c_greeting(uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
    ));
    assert!(header.contains(
        "KOVEN_API int32_t c_join(const uint8_t *arg0_ptr, size_t arg0_len, const uint8_t *arg1_ptr, size_t arg1_len, uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
    ));

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    // Static C11
    let static_exe = dir.path().join("host_static");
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
        .arg(dist.join("libv02_strout.a"))
        .arg("-o")
        .arg(&static_exe)
        .output()
        .expect("cc static");
    assert!(
        cc_static.status.success(),
        "C11 static compile failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&static_exe).output().expect("run static");
    assert_eq!(
        run_static.status.code(),
        Some(0),
        "static host failed:\n{}",
        String::from_utf8_lossy(&run_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "v02_strout_c11 ok"
    );

    // Runtime abort boundary tests on invalid output pointers
    for (mode, expected_msg) in [
        ("null_out_len", "null out_len pointer"),
        (
            "null_out_ptr_nonzero_cap",
            "null out_ptr passed with non-zero out_cap",
        ),
    ] {
        let abort_run = Command::new(&static_exe)
            .arg(mode)
            .output()
            .expect("run abort probe");
        assert!(
            !abort_run.status.success(),
            "mode {mode} must abort, got status {:?}",
            abort_run.status
        );
        let stderr = String::from_utf8_lossy(&abort_run.stderr);
        assert!(
            stderr.contains(expected_msg),
            "mode {mode} expected `{expected_msg}` on stderr, got:\n{stderr}"
        );
    }

    // Shared C11
    let shared_exe = dir.path().join("host_shared");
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
        .arg("-lv02_strout")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&shared_exe)
        .output()
        .expect("cc shared");
    assert!(
        cc_shared.status.success(),
        "C11 shared compile failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&shared_exe).output().expect("run shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "v02_strout_c11 ok"
    );

    // Shared C++17 (two-phase std::string wrapper)
    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let cpp_exe = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv02_strout")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_exe)
        .output()
        .expect("c++ shared");
    assert!(
        cxx.status.success(),
        "C++17 shared compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&cpp_exe).output().expect("run cpp");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "v02_strout_cpp17 ok"
    );
}

#[test]
fn cli_string_return_only_library_emits_stddef_without_stdbool() {
    let dir = TempDir::create("solo");
    let source = dir.path().join("solo.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, "fun banner(): String = \"koven-v0.2\"\n").expect("write solo.ko");

    let built = run_kovenc(&[
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "solo_banner",
        "--export",
        "banner:c_banner",
        "--out-dir",
        dist.to_str().unwrap(),
    ]);
    assert_eq!(
        built.status.code(),
        Some(0),
        "solo build failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let header = fs::read_to_string(dist.join("solo_banner.h")).expect("read header");
    assert!(header.contains("#include <stdint.h>\n#include <stddef.h>\n\n"));
    assert!(!header.contains("<stdbool.h>"));
    assert!(header.contains(
        "KOVEN_API int32_t c_banner(uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
    ));
}
