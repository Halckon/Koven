//! End-to-end v0.9 test verifying enriched callback nullable-slice contract
//! comments in generated C headers (`Unicode`, `bool bytes must be 0/1`, POD name).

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
            "koven-c-lib-v09-contract-{prefix}-{}-{nanos}-{id}",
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
value class FlagChar(val flag: Boolean, val ch: Char)

fun inspectOptChars(xs: List<Char>?, cb: (List<Char>?) -> Int): Int {
    return cb(xs)
}

fun inspectOptBools(xs: List<Boolean>?, cb: (List<Boolean>?) -> Int): Int {
    return cb(xs)
}

fun inspectOptFlagChars(xs: List<FlagChar>?, cb: (List<FlagChar>?) -> Int): Int {
    return cb(xs)
}
"#;

const C11_HOST: &str = r#"
#include "v09_contract.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

static int32_t count_chars(const uint32_t *ptr, size_t len, bool present, void *user_data) {
    (void)user_data;
    if (!present) return -1;
    return len > 0 ? (int32_t)ptr[0] : 0;
}

static int32_t count_bools(const bool *ptr, size_t len, bool present, void *user_data) {
    (void)user_data;
    if (!present) return -1;
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) {
        if (ptr[i]) acc += 1;
    }
    return acc;
}

static int32_t count_flag_chars(const FlagChar *ptr, size_t len, bool present, void *user_data) {
    (void)user_data;
    if (!present) return -1;
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) {
        if (ptr[i].flag) acc += (int32_t)ptr[i].ch;
    }
    return acc;
}

int main(void) {
    uint32_t chars[] = { 65, 66 };
    assert(c_inspect_opt_chars(NULL, 0, false, count_chars, NULL) == -1);
    assert(c_inspect_opt_chars(chars, 2, true, count_chars, NULL) == 65);

    bool bools[] = { true, false, true };
    assert(c_inspect_opt_bools(NULL, 0, false, count_bools, NULL) == -1);
    assert(c_inspect_opt_bools(bools, 3, true, count_bools, NULL) == 2);

    FlagChar items[] = { { true, 10 }, { false, 20 }, { true, 32 } };
    assert(c_inspect_opt_flag_chars(NULL, 0, false, count_flag_chars, NULL) == -1);
    assert(c_inspect_opt_flag_chars(items, 3, true, count_flag_chars, NULL) == 42);

    printf("c11_v09_contract ok\n");
    return 0;
}
"#;

#[test]
fn cli_v09_callback_nullable_slice_header_contracts_and_c11_roundtrip() {
    let dir = TempDir::create("header");
    let ko = dir.path().join("v09_contract.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v09_contract",
        "--out-dir",
        dist_str,
        "--export",
        "inspectOptChars:c_inspect_opt_chars",
        "--export",
        "inspectOptBools:c_inspect_opt_bools",
        "--export",
        "inspectOptFlagChars:c_inspect_opt_flag_chars",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v09_contract.h")).expect("read generated header");
    assert!(
        header.contains("arg0 nullable slice view (present=false => null, Unicode)"),
        "missing Char nullable slice callback contract:\n{header}"
    );
    assert!(
        header.contains("arg0 nullable slice view (present=false => null, bool bytes must be 0/1)"),
        "missing Bool nullable slice callback contract:\n{header}"
    );
    assert!(
        header.contains(
            "arg0 nullable FlagChar slice view (present=false => null, Unicode, bool bytes must be 0/1)"
        ),
        "missing FlagChar nullable slice callback contract:\n{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe_c = dir.path().join("host_c");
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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv09_contract")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v09_contract ok"
    );
}
