//! End-to-end C11 CLI test for C ABI v0.6 callbacks returning UTF-8 `String`
//! via the 2-stage caller buffer protocol:
//! `int32_t (*cb)(..., uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data)`.

use std::{
    fs,
    os::unix::process::ExitStatusExt,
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
            "koven-c-lib-v06-cb-str-ret-{prefix}-{}-{nanos}-{id}",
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

const SOURCE_KO: &str = r#"
fun callForString(mode: Int, cb: (Int) -> String): String {
    return cb(mode)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_str_ret.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int32_t produce_str(
    int32_t mode,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    (void)ud;
    const uint8_t *src = NULL;
    size_t len = 0;
    static const uint8_t utf8_hi[] = {
        0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD, 0xF0, 0x9F, 0xA6, 0x80 // "你好🦀"
    };
    static const uint8_t bad_utf8[] = { 0xFF, 0xFE };

    if (mode == 0) {
        src = NULL;
        len = 0;
    } else if (mode == 1) {
        src = (const uint8_t *)"hello-cb";
        len = 8;
    } else if (mode == 2) {
        src = utf8_hi;
        len = sizeof(utf8_hi);
    } else if (mode == 3) {
        src = bad_utf8;
        len = sizeof(bad_utf8);
    } else if (mode == 4) {
        *out_len = 0;
        return 2; // invalid status
    } else if (mode == 5) {
        *out_len = 4;
        return 0; // contract violation: 0 with non-zero out_len for cap=0
    } else {
        *out_len = 0;
        return 1; // contract violation: 1 with zero out_len for cap=0
    }

    *out_len = len;
    if (out_cap < len) {
        return 1;
    }
    if (len > 0) {
        memcpy(out_ptr, src, len);
    }
    return 0;
}

static int check_mode(int32_t mode, const uint8_t *expected, size_t expected_len) {
    uint8_t buf[64];
    size_t out_len = 0;
    int32_t st = c_call_for_string(mode, produce_str, NULL, buf, sizeof(buf), &out_len);
    if (st != 0 || out_len != expected_len) {
        fprintf(stderr, "mode=%d st=%d out_len=%zu expected=%zu\n", mode, st, out_len, expected_len);
        return 1;
    }
    if (expected_len > 0 && memcmp(buf, expected, expected_len) != 0) {
        fprintf(stderr, "mode=%d content mismatch\n", mode);
        return 2;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "bad_utf8") == 0) {
        uint8_t buf[16];
        size_t len = 0;
        return c_call_for_string(3, produce_str, NULL, buf, sizeof(buf), &len);
    }
    if (argc == 2 && strcmp(argv[1], "bad_status") == 0) {
        uint8_t buf[16];
        size_t len = 0;
        return c_call_for_string(4, produce_str, NULL, buf, sizeof(buf), &len);
    }
    if (argc == 2 && strcmp(argv[1], "bad_ok_nz") == 0) {
        uint8_t buf[16];
        size_t len = 0;
        return c_call_for_string(5, produce_str, NULL, buf, sizeof(buf), &len);
    }
    if (argc == 2 && strcmp(argv[1], "bad_small_z") == 0) {
        uint8_t buf[16];
        size_t len = 0;
        return c_call_for_string(6, produce_str, NULL, buf, sizeof(buf), &len);
    }

    if (check_mode(0, NULL, 0) != 0) return 10;
    if (check_mode(1, (const uint8_t *)"hello-cb", 8) != 0) return 11;
    static const uint8_t utf8_hi[] = {
        0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD, 0xF0, 0x9F, 0xA6, 0x80
    };
    if (check_mode(2, utf8_hi, sizeof(utf8_hi)) != 0) return 12;

    for (int i = 0; i < 500; ++i) {
        if (check_mode(i % 3,
                (i % 3 == 0) ? NULL : (i % 3 == 1 ? (const uint8_t *)"hello-cb" : utf8_hi),
                (i % 3 == 0) ? 0 : (i % 3 == 1 ? 8 : sizeof(utf8_hi))) != 0) {
            return 20;
        }
    }
    printf("v06_callback_string_ret ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_string_return_and_enforces_contracts() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_str_ret.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_str_ret",
        "--out-dir",
        dist_str,
        "--export",
        "callForString:c_call_for_string",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_str_ret.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains(
            "int32_t (*arg1_fn)(int32_t, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data), void *arg1_data"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host");
    let cc = Command::new("cc")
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
        .arg(dist.join("libv06_cb_str_ret.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_callback_string_ret ok"
    );

    for case in ["bad_utf8", "bad_status", "bad_ok_nz", "bad_small_z"] {
        let abort_run = Command::new(&exe).arg(case).output().expect("run abort");
        assert_eq!(
            abort_run.status.signal(),
            Some(6),
            "expected SIGABRT for case `{case}`, got {:?}",
            abort_run.status
        );
    }
}
