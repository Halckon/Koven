//! End-to-end CLI tests for C ABI v0.2 read-only `String` view parameters
//! (`const uint8_t *argN_ptr, size_t argN_len`), zero-copy UTF-8 boundary checks,
//! conditional `<stddef.h>`, and rejection of owned/exclusive `String` parameters.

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
            "koven-c-lib-v02-strview-{prefix}-{}-{nanos}-{id}",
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

const STRING_VIEW_LIB_SOURCE: &str = r#"
import koven.text.byteLength

fun strByteLen(s: String): Int = s.byteLength()

fun isGreeting(s: String): Boolean = s == "hello"

fun sameText(a: String, b: String): Boolean = a == b

fun textLessThan(a: String, b: String): Boolean = a < b

fun measureAndCompare(a: String, b: String, inout totalBytes: Int): Boolean {
    totalBytes = a.byteLength() + b.byteLength()
    return a == b
}
"#;

const C11_STRING_VIEW_HOST: &str = r#"
#include "v02_strview.h"
#include "v02_strview.h"
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int check(bool cond, const char *label) {
    if (!cond) {
        fprintf(stderr, "FAIL: %s\n", label);
        return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "null_nonzero") == 0) {
            (void)v02_str_len(NULL, 3);
            return 0;
        }
        if (strcmp(argv[1], "len_overflow") == 0) {
            const uint8_t b = 'a';
            (void)v02_str_len(&b, (size_t)INT32_MAX + 1u);
            return 0;
        }
        if (strcmp(argv[1], "invalid_utf8_ff") == 0) {
            const uint8_t bad[2] = { 0x61u, 0xFFu };
            (void)v02_str_len(bad, sizeof(bad));
            return 0;
        }
        if (strcmp(argv[1], "invalid_utf8_overlong") == 0) {
            const uint8_t bad[2] = { 0xC0u, 0x80u };
            (void)v02_str_len(bad, sizeof(bad));
            return 0;
        }
        if (strcmp(argv[1], "invalid_utf8_surrogate") == 0) {
            const uint8_t bad[3] = { 0xEDu, 0xA0u, 0x80u };
            (void)v02_str_len(bad, sizeof(bad));
            return 0;
        }
        if (strcmp(argv[1], "invalid_utf8_truncated") == 0) {
            const uint8_t bad[2] = { 0xE4u, 0xBDu };
            (void)v02_str_len(bad, sizeof(bad));
            return 0;
        }
        if (strcmp(argv[1], "second_arg_invalid_utf8") == 0) {
            const uint8_t ok[2] = { 'o', 'k' };
            const uint8_t bad[1] = { 0x80u };
            (void)v02_same_text(ok, sizeof(ok), bad, sizeof(bad));
            return 0;
        }
        fprintf(stderr, "unknown mode: %s\n", argv[1]);
        return 2;
    }

    /* Empty string: both NULL + 0 and non-NULL + 0 are valid. */
    const uint8_t empty_buf[1] = { 0 };
    if (check(v02_str_len(NULL, 0) == 0, "null+0 len")) return 1;
    if (check(v02_str_len(empty_buf, 0) == 0, "nonnull+0 len")) return 1;
    if (check(v02_same_text(NULL, 0, empty_buf, 0), "null+0 == nonnull+0")) return 1;
    if (check(!v02_is_greeting(NULL, 0), "empty != hello")) return 1;

    /* ASCII greeting */
    const uint8_t hello[5] = { 'h', 'e', 'l', 'l', 'o' };
    const uint8_t world[5] = { 'w', 'o', 'r', 'l', 'd' };
    if (check(v02_str_len(hello, sizeof(hello)) == 5, "hello len")) return 1;
    if (check(v02_is_greeting(hello, sizeof(hello)), "hello is greeting")) return 1;
    if (check(!v02_is_greeting(world, sizeof(world)), "world not greeting")) return 1;
    if (check(v02_text_lt(hello, sizeof(hello), world, sizeof(world)), "hello < world")) return 1;
    if (check(!v02_text_lt(world, sizeof(world), hello, sizeof(hello)), "!(world < hello)")) return 1;

    /* Multi-byte UTF-8: "你好🌍" (3 + 3 + 4 = 10 bytes) */
    const uint8_t utf8_text[10] = {
        0xE4u, 0xBDu, 0xA0u,
        0xE5u, 0xA5u, 0xBDu,
        0xF0u, 0x9Fu, 0x8Cu, 0x8Du
    };
    if (check(v02_str_len(utf8_text, sizeof(utf8_text)) == 10, "utf8 len == 10")) return 1;
    if (check(v02_same_text(utf8_text, sizeof(utf8_text), utf8_text, sizeof(utf8_text)), "utf8 self eq")) return 1;

    /* Embedded NUL bytes are valid UTF-8 and preserved by explicit length. */
    const uint8_t nul_a[3] = { 'a', 0x00u, 'b' };
    const uint8_t nul_b[3] = { 'a', 0x00u, 'c' };
    if (check(v02_str_len(nul_a, sizeof(nul_a)) == 3, "embedded NUL len == 3")) return 1;
    if (check(v02_same_text(nul_a, sizeof(nul_a), nul_a, sizeof(nul_a)), "embedded NUL eq")) return 1;
    if (check(!v02_same_text(nul_a, sizeof(nul_a), nul_b, sizeof(nul_b)), "embedded NUL neq")) return 1;
    if (check(v02_text_lt(nul_a, sizeof(nul_a), nul_b, sizeof(nul_b)), "a\\0b < a\\0c")) return 1;

    /* Mixed signature: (StringView, StringView, inout Int) -> Boolean */
    int32_t total = -1;
    bool eq1 = v02_measure_and_compare(utf8_text, sizeof(utf8_text), hello, sizeof(hello), &total);
    if (check(!eq1 && total == 15, "mixed mismatch total=15")) return 1;
    bool eq2 = v02_measure_and_compare(hello, sizeof(hello), hello, sizeof(hello), &total);
    if (check(eq2 && total == 10, "mixed match total=10")) return 1;

    printf("c11_string_view ok\n");
    return 0;
}
"#;

const CPP17_STRING_VIEW_HOST: &str = r#"
#include "v02_strview.h"
#include <cstdint>
#include <iostream>
#include <string_view>

int main() {
    std::string_view a = "hello";
    std::string_view b = "hello";
    int32_t total = 0;
    bool same = v02_measure_and_compare(
        reinterpret_cast<const uint8_t *>(a.data()), a.size(),
        reinterpret_cast<const uint8_t *>(b.data()), b.size(),
        &total);
    if (!same || total != 10) {
        std::cerr << "FAIL cpp17 string_view\n";
        return 1;
    }
    if (v02_str_len(nullptr, 0) != 0) {
        std::cerr << "FAIL cpp17 null+0\n";
        return 1;
    }
    std::cout << "cpp17_string_view ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v02_string_view_input_and_enforces_runtime_utf8_and_bounds_aborts() {
    let dir = TempDir::create("e2e");
    let source = dir.path().join("strview.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, STRING_VIEW_LIB_SOURCE).expect("write strview.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v02_strview",
            "--export",
            "strByteLen:v02_str_len",
            "--export",
            "isGreeting:v02_is_greeting",
            "--export",
            "sameText:v02_same_text",
            "--export",
            "textLessThan:v02_text_lt",
            "--export",
            "measureAndCompare:v02_measure_and_compare",
            "--out-dir",
            dist_str,
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} StringView build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v02_strview.h")).expect("read v02_strview.h");
    assert!(
        header.contains("#include <stdint.h>\n#include <stddef.h>\n#include <stdbool.h>\n"),
        "expected stdint + stddef + stdbool includes:\n{header}"
    );
    for proto in [
        "KOVEN_API int32_t v02_str_len(const uint8_t *arg0_ptr, size_t arg0_len);",
        "KOVEN_API bool v02_is_greeting(const uint8_t *arg0_ptr, size_t arg0_len);",
        "KOVEN_API bool v02_same_text(const uint8_t *arg0_ptr, size_t arg0_len, const uint8_t *arg1_ptr, size_t arg1_len);",
        "KOVEN_API bool v02_measure_and_compare(const uint8_t *arg0_ptr, size_t arg0_len, const uint8_t *arg1_ptr, size_t arg1_len, int32_t *arg2);",
    ] {
        assert!(header.contains(proto), "missing `{proto}` in:\n{header}");
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_STRING_VIEW_HOST).expect("write host.c");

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
        .arg(dist.join("libv02_strview.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static StringView host");
    assert!(
        cc_static.status.success(),
        "C11 static compile failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_c_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static host");
    assert_eq!(
        run_c_static.status.code(),
        Some(0),
        "C11 static host failed:\n{}",
        String::from_utf8_lossy(&run_c_static.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_string_view ok"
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
        .arg("-lv02_strview")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared StringView host");
    assert!(
        cc_shared.status.success(),
        "C11 shared compile failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared host");
    assert_eq!(
        run_c_shared.status.code(),
        Some(0),
        "C11 shared host failed:\n{}",
        String::from_utf8_lossy(&run_c_shared.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_string_view ok"
    );

    // Deterministic abort boundary checks across static & shared binaries.
    let abort_cases: &[(&str, &str)] = &[
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI String parameter",
        ),
        (
            "len_overflow",
            "byte length exceeds maximum Koven String length in C ABI parameter",
        ),
        (
            "invalid_utf8_ff",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
        (
            "invalid_utf8_overlong",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
        (
            "invalid_utf8_surrogate",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
        (
            "invalid_utf8_truncated",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
        (
            "second_arg_invalid_utf8",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
    ];
    for exe in [&c_static_exe, &c_shared_exe] {
        for &(mode, expected_msg) in abort_cases {
            let abort_run = Command::new(exe)
                .arg(mode)
                .output()
                .expect("run abort case");
            assert!(
                !abort_run.status.success(),
                "expected abort for mode `{mode}` on {}, but exited cleanly",
                exe.display()
            );
            let stderr = String::from_utf8_lossy(&abort_run.stderr);
            assert!(
                stderr.contains(expected_msg),
                "expected `{expected_msg}` on stderr for `{mode}`, got:\n{stderr}"
            );
        }
    }

    // C++17 host against shared library.
    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_STRING_VIEW_HOST).expect("write host.cpp");
    let cpp_exe = dir.path().join("cpp_shared");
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
        .arg("-lv02_strview")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_exe)
        .output()
        .expect("compile C++17 StringView host");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&cpp_exe).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_string_view ok"
    );
}

#[test]
fn cli_rejects_consume_and_inout_string_parameters_and_omits_stddef_for_scalars() {
    let dir = TempDir::create("reject");
    let source = dir.path().join("reject.ko");
    let dist = dir.path().join("dist");
    fs::write(
        &source,
        r#"
fun takeOwned(own s: String): Int = 0
fun mutateStr(inout s: String): Unit { s = "x" }
fun scalarOnly(x: Int): Int = x + 1
"#,
    )
    .expect("write reject.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for (fn_name, export_name) in [("takeOwned", "c_take_owned"), ("mutateStr", "c_mutate_str")] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "rej_str",
            "--export",
            &format!("{fn_name}:{export_name}"),
            "--out-dir",
            dist_str,
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "expected `{fn_name}` to be rejected"
        );
    }

    let ok = run_kovenc(&[
        "build",
        source_str,
        "--lib-kind",
        "static",
        "--lib-name",
        "scalar_only",
        "--export",
        "scalarOnly:c_scalar_only",
        "--out-dir",
        dist_str,
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "scalar build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let header = fs::read_to_string(dist.join("scalar_only.h")).expect("read scalar_only.h");
    assert!(
        !header.contains("<stddef.h>"),
        "scalar-only header must omit <stddef.h>:\n{header}"
    );
}
