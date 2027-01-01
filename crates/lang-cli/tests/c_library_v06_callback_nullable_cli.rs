//! End-to-end C11 CLI test for C ABI v0.6 nullable scalar (`const T *`) and
//! nullable POD value class (`const S *`) parameters inside synchronous callbacks.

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
            "koven-c-lib-v06-cb-null-{prefix}-{}-{nanos}-{id}",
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
value class OptPt(val x: Int, val ok: Boolean)

fun callNullable(
    a: Int?,
    b: Boolean?,
    p: OptPt?,
    cb: (Int?, Boolean?, OptPt?) -> Int
): Int {
    return cb(a, b, p)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_null.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t on_opt(const int32_t *a, const bool *b, const OptPt *p, void *ud) {
    int32_t base = *(const int32_t *)ud;
    int32_t sum = base;
    if (a != NULL) {
        sum += *a;
    }
    if (b != NULL) {
        // Must be strictly normalized to 0 or 1.
        uint8_t raw = 0;
        memcpy(&raw, b, 1);
        if (raw > 1) {
            return -999;
        }
        sum += (*b ? 100 : 10);
    }
    if (p != NULL) {
        uint8_t raw_ok = 0;
        memcpy(&raw_ok, &p->ok, 1);
        if (raw_ok > 1) {
            return -998;
        }
        sum += p->x + (p->ok ? 1000 : 0);
    }
    return sum;
}

int main(void) {
    int32_t base = 5;
    // All NULL -> 5
    int32_t r0 = c_call_nullable(NULL, NULL, NULL, on_opt, &base);
    if (r0 != 5) {
        fprintf(stderr, "r0=%d\n", r0);
        return 1;
    }
    // Dirty bool bytes (0x07 -> true, 0x05 -> true) must arrive normalized as 1.
    int32_t a = 20;
    uint8_t b_raw = 0x07;
    OptPt p = { 7, false };
    uint8_t ok_raw = 0x05;
    memcpy(&p.ok, &ok_raw, 1);
    int32_t r1 = c_call_nullable(&a, (const bool *)&b_raw, &p, on_opt, &base);
    // 5 + 20 + 100 + 7 + 1000 = 1132
    if (r1 != 1132) {
        fprintf(stderr, "r1=%d\n", r1);
        return 2;
    }
    // False bool + false OptPt.ok -> 5 + 20 + 10 + 7 = 42
    bool b_false = false;
    OptPt p_false = { 7, false };
    int32_t r2 = c_call_nullable(&a, &b_false, &p_false, on_opt, &base);
    if (r2 != 42) {
        fprintf(stderr, "r2=%d\n", r2);
        return 3;
    }
    printf("v06_callback_nullable ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_nullable_params() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_null.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_null",
        "--out-dir",
        dist_str,
        "--export",
        "callNullable:c_call_nullable",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_null.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_call_nullable(const int32_t *arg0, const bool *arg1, const OptPt *arg2, int32_t (*arg3_fn)(const int32_t *, const bool *, const OptPt *, void *user_data), void *arg3_data);"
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
        .arg(dist.join("libv06_cb_null.a"))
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
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_callback_nullable ok"
    );
}
