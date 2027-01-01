//! End-to-end C11 CLI test for C ABI v0.6 callback POD struct returns containing
//! `Boolean` and `Char` fields (both direct and nullable `Pod?`):
//! - Raw even non-zero byte `0x2A` in a `bool` field is normalized to `true`
//! - Valid 4-byte Unicode scalar `0x1F680` round-trips cleanly
//! - Invalid surrogate `0xD800` aborts with SIGABRT in both direct and nullable paths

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
            "koven-c-lib-v06-cb-pod-bc-{prefix}-{}-{nanos}-{id}",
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
value class FlaggedChar(val flag: Boolean, val ch: Char)

fun readDirect(mode: Int, cb: (Int) -> FlaggedChar): UInt {
    val item = cb(mode)
    val base = if (item.flag) { 10000000u } else { 0u }
    return base + item.ch.code.toUInt()
}

fun readNullable(mode: Int, cb: (Int) -> FlaggedChar?): UInt {
    val item = cb(mode)
    if (item == null) {
        return 0u
    }
    val base = if (item.flag) { 20000000u } else { 0u }
    return base + item.ch.code.toUInt()
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_pod_bc.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static void set_flagged(FlaggedChar *out_val, uint8_t raw_flag, uint32_t ch) {
    memset(out_val, 0, sizeof(*out_val));
    memcpy(&out_val->flag, &raw_flag, 1);
    out_val->ch = ch;
}

static void direct_cb(int32_t mode, FlaggedChar *out_val, void *ud) {
    (void)ud;
    if (mode == 0) {
        set_flagged(out_val, 0x00, 0x41u); // false, 'A'
    } else if (mode == 1) {
        set_flagged(out_val, 0x2A, 0x1F680u); // even non-zero -> true, '🚀'
    } else {
        set_flagged(out_val, 0x01, 0xD800u); // invalid surrogate -> SIGABRT
    }
}

static bool nullable_cb(int32_t mode, FlaggedChar *out_val, void *ud) {
    (void)ud;
    if (mode == 0) {
        return false; // null
    }
    if (mode == 1) {
        set_flagged(out_val, 0x2A, 0x1F680u); // even non-zero -> true, '🚀'
        return true;
    }
    if (mode == 2) {
        set_flagged(out_val, 0x00, 0x5Au); // false, 'Z'
        return true;
    }
    set_flagged(out_val, 0x01, 0xD800u); // invalid surrogate -> SIGABRT
    return true;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "bad_direct_char") == 0) {
        return (int)c_read_direct(2, direct_cb, NULL);
    }
    if (argc == 2 && strcmp(argv[1], "bad_nullable_char") == 0) {
        return (int)c_read_nullable(3, nullable_cb, NULL);
    }

    if (c_read_direct(0, direct_cb, NULL) != 0x41u) return 1;
    if (c_read_direct(1, direct_cb, NULL) != 10000000u + 0x1F680u) return 2;

    if (c_read_nullable(0, nullable_cb, NULL) != 0u) return 3;
    if (c_read_nullable(1, nullable_cb, NULL) != 20000000u + 0x1F680u) return 4;
    if (c_read_nullable(2, nullable_cb, NULL) != 0x5Au) return 5;

    printf("v06_callback_pod_bool_char ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_pod_bool_char_direct_and_nullable_ret() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_pod_bc.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_pod_bc",
        "--out-dir",
        dist_str,
        "--export",
        "readDirect:c_read_direct",
        "--export",
        "readNullable:c_read_nullable",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_pod_bc.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains("/* Contract: arg1: non-null synchronous borrowed callback (must not escape, writes non-null out_val, bool-normalized, Unicode) */"),
        "{header}"
    );
    assert!(
        header.contains("void (*arg1_fn)(int32_t, FlaggedChar *out_val, void *user_data)"),
        "{header}"
    );
    assert!(
        header.contains("bool (*arg1_fn)(int32_t, FlaggedChar *out_val, void *user_data)"),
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
        .arg(dist.join("libv06_cb_pod_bc.a"))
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
        "v06_callback_pod_bool_char ok"
    );

    for case in ["bad_direct_char", "bad_nullable_char"] {
        let abort_run = Command::new(&exe)
            .arg(case)
            .output()
            .expect("run abort case");
        assert_eq!(
            abort_run.status.signal(),
            Some(6),
            "case {case} did not SIGABRT"
        );
    }
}
