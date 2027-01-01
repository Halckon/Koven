//! Regression test for `module_lowering.rs` `needs_allocation` including
//! `CLibraryExportPlan::has_inout_string()`: exports that take `inout String`
//! without mutating/allocating inside the Koven body must still declare `malloc`.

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
            "koven-c-lib-v07-io-nomut-{prefix}-{}-{nanos}-{id}",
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
fun touchUnit(inout s: String) {
}

fun touchLen(inout s: String): Int {
    return s.length
}

fun touchOpt(inout s: String, emit: Boolean): String? {
    if (emit) {
        return "✓"
    }
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v07_io_nomut.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* Empty NULL+0 */
    size_t l0 = 0;
    assert(c_touch_unit(NULL, 0, &l0) == 0 && l0 == 0);

    /* Non-empty UTF-8 untouched */
    uint8_t buf[16] = "你好";
    size_t l1 = 6;
    assert(c_touch_unit(buf, sizeof(buf), &l1) == 0);
    assert(l1 == 6 && memcmp(buf, "你好", 6) == 0);

    int32_t out_len = -1;
    assert(c_touch_len(buf, sizeof(buf), &l1, &out_len) == 0);
    assert(out_len == 6 && l1 == 6);

    uint8_t ret[8];
    size_t rlen = 0;
    assert(c_touch_opt(buf, sizeof(buf), &l1, true, ret, sizeof(ret), &rlen) == 0);
    assert(rlen == 3 && memcmp(ret, "✓", 3) == 0);

    size_t sentinel = 99;
    assert(c_touch_opt(NULL, 0, &l0, false, NULL, 0, &sentinel) == 2);
    assert(l0 == 0 && sentinel == 99);

    printf("c11_v07_io_nomut ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_without_body_mutation() {
    let dir = TempDir::create("nomut");
    let ko = dir.path().join("v07_io_nomut.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_nomut",
        "--out-dir",
        dist_str,
        "--export",
        "touchUnit:c_touch_unit",
        "--export",
        "touchLen:c_touch_len",
        "--export",
        "touchOpt:c_touch_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_io_nomut")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_io_nomut ok"
    );
}
