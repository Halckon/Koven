//! End-to-end C11 CLI test for C ABI v0.6 callbacks returning nullable scalar (`T?`)
//! and nullable POD value class (`S?`) via `bool (*cb)(..., T/S *out_val, void *user_data)`.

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
            "koven-c-lib-v06-cb-null-ret-{prefix}-{}-{nanos}-{id}",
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
value class Tag(val code: Int, val active: Boolean)

fun queryScalar(x: Int, cb: (Int) -> Int?): Int {
    val res = cb(x)
    return res ?: -1
}

fun queryPod(x: Int, cb: (Int) -> Tag?): Int {
    val res = cb(x)
    return if (res != null) {
        if (res.active) res.code * 10 else res.code
    } else {
        -2
    }
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_null_ret.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static bool scalar_cb(int32_t x, int32_t *out_val, void *ud) {
    (void)ud;
    if (x < 0) {
        return false;
    }
    *out_val = x + 100;
    return true;
}

static bool pod_cb(int32_t x, Tag *out_val, void *ud) {
    (void)ud;
    if (x < 0) {
        return false;
    }
    out_val->code = x;
    uint8_t dirty = (x % 2 == 0) ? 0x55 : 0x00;
    memcpy(&out_val->active, &dirty, 1);
    return true;
}

int main(void) {
    if (c_query_scalar(-5, scalar_cb, NULL) != -1) {
        return 1;
    }
    if (c_query_scalar(7, scalar_cb, NULL) != 107) {
        return 2;
    }
    if (c_query_pod(-1, pod_cb, NULL) != -2) {
        return 3;
    }
    if (c_query_pod(4, pod_cb, NULL) != 40) {
        return 4;
    }
    if (c_query_pod(5, pod_cb, NULL) != 5) {
        return 5;
    }
    printf("v06_callback_nullable_ret ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_returning_nullable_scalar_and_pod() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_null_ret.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_null_ret",
        "--out-dir",
        dist_str,
        "--export",
        "queryScalar:c_query_scalar",
        "--export",
        "queryPod:c_query_pod",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_null_ret.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains("bool (*arg1_fn)(int32_t, int32_t *out_val, void *user_data)"),
        "{header}"
    );
    assert!(
        header.contains("bool (*arg1_fn)(int32_t, Tag *out_val, void *user_data)"),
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
        .arg(dist.join("libv06_cb_null_ret.a"))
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
        "v06_callback_nullable_ret ok"
    );
}
