//! End-to-end CLI tests for C ABI v0.5 caller-buffered `inout String`:
//! - Maps `inout s: String` -> `(uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len)`
//!   returning `int32_t` (`0` = ok, `1` = buffer too small, `*argN_len` always updated)
//! - Tests happy path, `buffer_too_small`, empty `NULL+0`, multiple `inout String`,
//!   all runtime abort probes (`null_len`, `len_gt_cap`, `null_nonzero`, `invalid_utf8`),
//!   and compile-time rejection of `inout String` on non-`Unit` return functions.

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
            "koven-c-lib-v05-inout-string-{prefix}-{}-{nanos}-{id}",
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

const INOUT_STRING_KOVEN_SRC: &str = r#"
fun appendSuffix(inout s: String, suffix: String) {
    s = s + suffix
}

fun growBoth(inout a: String, inout b: String) {
    a = a + "!"
    b = b + "???"
}

fun tagAndCount(inout s: String, inout count: Int, suffix: String) {
    s = s + suffix
    count = count + 1
}

fun appendAndNonEmpty(inout s: String, suffix: String): Boolean {
    s = s + suffix
    return s.length > 0
}

value class AppendStats(val oldLen: Int, val newLen: Int, val grew: Boolean)

fun appendWithStats(inout s: String, suffix: String): AppendStats {
    val oldLen = s.length
    s = s + suffix
    return AppendStats(oldLen, s.length, s.length > oldLen)
}
"#;

const C11_INOUT_STRING_HOST: &str = r#"
#include "v05_inout_string.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_len") == 0) {
        uint8_t buf[16] = {0};
        (void)c_append_suffix(buf, sizeof(buf), NULL, (const uint8_t *)"!", 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "len_gt_cap") == 0) {
        uint8_t buf[4] = "abc";
        size_t len = 5;
        (void)c_append_suffix(buf, sizeof(buf), &len, (const uint8_t *)"!", 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_nonzero") == 0) {
        size_t len = 2;
        (void)c_append_suffix(NULL, 4, &len, (const uint8_t *)"!", 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "invalid_utf8") == 0) {
        uint8_t buf[4] = { 0xFF, 0xFE, 0, 0 };
        size_t len = 2;
        (void)c_append_suffix(buf, sizeof(buf), &len, (const uint8_t *)"!", 1);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_out_val") == 0) {
        uint8_t buf[8] = "hi";
        size_t len = 2;
        (void)c_append_and_non_empty(buf, sizeof(buf), &len, (const uint8_t *)"!", 1, NULL);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_stats_out_val") == 0) {
        uint8_t buf[8] = "hi";
        size_t len = 2;
        (void)c_append_with_stats(buf, sizeof(buf), &len, (const uint8_t *)"!", 1, NULL);
        return 0;
    }

    // 1. Happy path: fits in buffer
    uint8_t buf[16] = "hi";
    size_t len = 2;
    int32_t rc = c_append_suffix(buf, sizeof(buf), &len, (const uint8_t *)" world", 6);
    if (rc != 0 || len != 8 || memcmp(buf, "hi world", 8) != 0) {
        fprintf(stderr, "happy path mismatch: rc=%d len=%zu\n", rc, len);
        return 1;
    }

    // 2. Buffer too small: status == 1, *len updated, buffer left untouched
    uint8_t small[4] = "ab";
    len = 2;
    rc = c_append_suffix(small, sizeof(small), &len, (const uint8_t *)"cdef", 4);
    if (rc != 1 || len != 6 || memcmp(small, "ab", 2) != 0) {
        fprintf(stderr, "too_small mismatch: rc=%d len=%zu\n", rc, len);
        return 2;
    }

    // 3. Empty NULL + cap==0 + *len==0 with empty suffix succeeds
    len = 0;
    rc = c_append_suffix(NULL, 0, &len, NULL, 0);
    if (rc != 0 || len != 0) {
        fprintf(stderr, "empty NULL+0 mismatch: rc=%d len=%zu\n", rc, len);
        return 3;
    }

    // 4. Empty NULL + cap==0 + *len==0 with non-empty suffix returns 1 and reports required length
    len = 0;
    rc = c_append_suffix(NULL, 0, &len, (const uint8_t *)"ok", 2);
    if (rc != 1 || len != 2) {
        fprintf(stderr, "empty grow mismatch: rc=%d len=%zu\n", rc, len);
        return 4;
    }

    // 5. Multiple inout String: first fits, second too small -> returns 1, first is written back, both lengths updated
    uint8_t a[8] = "x";
    size_t a_len = 1;
    uint8_t b[3] = "y";
    size_t b_len = 1;
    rc = c_grow_both(a, sizeof(a), &a_len, b, sizeof(b), &b_len);
    if (rc != 1 || a_len != 2 || memcmp(a, "x!", 2) != 0 || b_len != 4 || memcmp(b, "y", 1) != 0) {
        fprintf(stderr, "grow_both mismatch: rc=%d a_len=%zu b_len=%zu\n", rc, a_len, b_len);
        return 5;
    }

    // 6. Multi-byte UTF-8 roundtrip and too-small check
    uint8_t ubuf[32] = "\xe4\xbd\xa0\xe5\xa5\xbd";
    len = 6;
    const uint8_t *usfx = (const uint8_t *)" \xf0\x9f\x9a\x80";
    rc = c_append_suffix(ubuf, sizeof(ubuf), &len, usfx, 5);
    if (rc != 0 || len != 11 || memcmp(ubuf, "\xe4\xbd\xa0\xe5\xa5\xbd \xf0\x9f\x9a\x80", 11) != 0) {
        fprintf(stderr, "utf8 roundtrip mismatch: rc=%d len=%zu\n", rc, len);
        return 6;
    }
    uint8_t usmall[8] = "\xe4\xbd\xa0\xe5\xa5\xbd";
    len = 6;
    rc = c_append_suffix(usmall, sizeof(usmall), &len, usfx, 5);
    if (rc != 1 || len != 11 || memcmp(usmall, "\xe4\xbd\xa0\xe5\xa5\xbd", 6) != 0) {
        fprintf(stderr, "utf8 too_small mismatch: rc=%d len=%zu\n", rc, len);
        return 7;
    }

    // 7. Combined inout String + inout Int writeback
    uint8_t tbuf[16] = "v";
    size_t tlen = 1;
    int32_t count = 4;
    rc = c_tag_and_count(tbuf, sizeof(tbuf), &tlen, &count, (const uint8_t *)"0.5", 3);
    if (rc != 0 || tlen != 4 || memcmp(tbuf, "v0.5", 4) != 0 || count != 5) {
        fprintf(stderr, "tag_and_count mismatch: rc=%d tlen=%zu count=%d\n", rc, tlen, count);
        return 8;
    }

    // 8. 1000-iteration loop regression
    for (int i = 0; i < 1000; i++) {
        uint8_t lbuf[16] = "k";
        size_t llen = 1;
        if (c_append_suffix(lbuf, sizeof(lbuf), &llen, (const uint8_t *)"oven", 4) != 0 || llen != 5) {
            return 9;
        }
        uint8_t lsmall[3] = "k";
        size_t slen = 1;
        if (c_append_suffix(lsmall, sizeof(lsmall), &slen, (const uint8_t *)"oven", 4) != 1 || slen != 5) {
            return 10;
        }
    }

    // 9. Combined inout String + Direct bool return via out_val
    uint8_t bbuf[16] = "a";
    size_t blen = 1;
    bool non_empty = false;
    rc = c_append_and_non_empty(bbuf, sizeof(bbuf), &blen, (const uint8_t *)"b", 1, &non_empty);
    if (rc != 0 || blen != 2 || memcmp(bbuf, "ab", 2) != 0 || !non_empty) {
        fprintf(stderr, "append_and_non_empty mismatch: rc=%d blen=%zu non_empty=%d\n", rc, blen, non_empty);
        return 11;
    }
    blen = 0;
    non_empty = true;
    rc = c_append_and_non_empty(NULL, 0, &blen, NULL, 0, &non_empty);
    if (rc != 0 || blen != 0 || non_empty) {
        fprintf(stderr, "append_and_non_empty empty mismatch: rc=%d blen=%zu non_empty=%d\n", rc, blen, non_empty);
        return 12;
    }

    // 10. Combined inout String + POD struct (with bool) return via out_val
    uint8_t pbuf[16] = "hi";
    size_t plen = 2;
    AppendStats stats = { -1, -1, false };
    rc = c_append_with_stats(pbuf, sizeof(pbuf), &plen, (const uint8_t *)" there", 6, &stats);
    if (rc != 0 || plen != 8 || memcmp(pbuf, "hi there", 8) != 0 || stats.oldLen != 2 || stats.newLen != 8 || !stats.grew) {
        fprintf(stderr, "append_with_stats mismatch: rc=%d plen=%zu old=%d new=%d grew=%d\n", rc, plen, stats.oldLen, stats.newLen, stats.grew);
        return 13;
    }
    uint8_t psmall[4] = "hi";
    plen = 2;
    stats.oldLen = -1;
    stats.newLen = -1;
    stats.grew = false;
    rc = c_append_with_stats(psmall, sizeof(psmall), &plen, (const uint8_t *)" there", 6, &stats);
    if (rc != 1 || plen != 8 || stats.oldLen != 2 || stats.newLen != 8 || !stats.grew) {
        fprintf(stderr, "append_with_stats too_small mismatch: rc=%d plen=%zu old=%d new=%d grew=%d\n", rc, plen, stats.oldLen, stats.newLen, stats.grew);
        return 14;
    }
    stats.grew = true;
    rc = c_append_with_stats(pbuf, sizeof(pbuf), &plen, NULL, 0, &stats);
    if (rc != 0 || plen != 8 || stats.oldLen != 8 || stats.newLen != 8 || stats.grew) {
        fprintf(stderr, "append_with_stats noop mismatch: rc=%d plen=%zu old=%d new=%d grew=%d\n", rc, plen, stats.oldLen, stats.newLen, stats.grew);
        return 15;
    }

    printf("c11_v05_inout_string ok\n");
    return 0;
}
"#;

const CPP17_INOUT_STRING_HOST: &str = r#"
#include "v05_inout_string.h"
#include <cstdint>
#include <cstring>
#include <iostream>

int main() {
    uint8_t buf[16] = "hi";
    size_t len = 2;
    const char *sfx = " c++";
    if (c_append_suffix(buf, sizeof(buf), &len, reinterpret_cast<const uint8_t *>(sfx), 4) != 0) {
        return 1;
    }
    if (len != 6 || std::memcmp(buf, "hi c++", 6) != 0) {
        return 2;
    }
    int32_t count = 10;
    if (c_tag_and_count(buf, sizeof(buf), &len, &count, reinterpret_cast<const uint8_t *>("17"), 2) != 0) {
        return 3;
    }
    if (len != 8 || std::memcmp(buf, "hi c++17", 8) != 0 || count != 11) {
        return 4;
    }
    std::cout << "cpp17_v05_inout_string ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v05_inout_string_and_enforces_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_inout_string.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, INOUT_STRING_KOVEN_SRC).expect("write v05_inout_string.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_inout_string",
            "--out-dir",
            dist_str,
            "--export",
            "appendSuffix:c_append_suffix",
            "--export",
            "growBoth:c_grow_both",
            "--export",
            "tagAndCount:c_tag_and_count",
            "--export",
            "appendAndNonEmpty:c_append_and_non_empty",
            "--export",
            "appendWithStats:c_append_with_stats",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 inout String build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_inout_string.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_append_suffix(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, const uint8_t *arg1_ptr, size_t arg1_len);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_grow_both(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, uint8_t *arg1_ptr, size_t arg1_cap, size_t *arg1_len);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_tag_and_count(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, int32_t *arg1, const uint8_t *arg2_ptr, size_t arg2_len);"
        ),
        "{header}"
    );
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_append_and_non_empty(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, const uint8_t *arg1_ptr, size_t arg1_len, bool *out_val);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_INOUT_STRING_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_inout_string.a"))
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
        "c11_v05_inout_string ok"
    );

    for (probe, expected_msg) in [
        (
            "null_len",
            "null len pointer passed to C ABI inout String parameter",
        ),
        (
            "len_gt_cap",
            "inout String length exceeds buffer capacity in C ABI parameter",
        ),
        (
            "null_nonzero",
            "null pointer passed with non-zero length to C ABI inout String parameter",
        ),
        (
            "invalid_utf8",
            "invalid UTF-8 passed to C ABI inout String parameter",
        ),
        (
            "null_out_val",
            "null out_val pointer passed to C ABI scalar return",
        ),
        (
            "null_stats_out_val",
            "null out_val pointer passed to C ABI struct return",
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
        .arg("-lv05_inout_string")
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
        "c11_v05_inout_string ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_INOUT_STRING_HOST).expect("write host.cpp");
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
        .arg("-lv05_inout_string")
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
        "cpp17_v05_inout_string ok"
    );

    let reject_src = dir.path().join("bad_str_ret.ko");
    fs::write(
        &reject_src,
        "fun badStrRet(inout s: String): String { s = s + \"!\"; return \"x\" }\n",
    )
    .expect("write negative test source");
    let bad_out = run_kovenc(&[
        "build",
        reject_src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "bad_v05_inout_string",
        "--out-dir",
        dist_str,
        "--export",
        "badStrRet",
    ]);
    assert_ne!(
        bad_out.status.code(),
        Some(0),
        "expected build rejection for inout String with String return"
    );
    let bad_stderr = String::from_utf8_lossy(&bad_out.stderr);
    assert!(
        bad_stderr.contains(
            "inout String parameters are only supported on Unit-, scalar-, POD-struct-, opaque-handle-, or nullable-String-returning functions"
        ),
        "unexpected stderr:\n{bad_stderr}"
    );
}
