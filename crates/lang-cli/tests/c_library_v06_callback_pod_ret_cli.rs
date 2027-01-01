//! End-to-end C11 CLI test for C ABI v0.6 callbacks returning a POD value class
//! via out-pointer: `void (*cb)(..., S *out_val, void *user_data)`.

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
            "koven-c-lib-v06-cb-pod-ret-{prefix}-{}-{nanos}-{id}",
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
value class Pair(val value: Int, val flag: Boolean)

fun evalPair(x: Int, cb: (Int) -> Pair): Int {
    val p = cb(x)
    return if (p.flag) p.value * 2 else p.value + 1
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_pod_ret.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static void produce(int32_t x, Pair *out_val, void *ud) {
    int32_t offset = *(const int32_t *)ud;
    out_val->value = x + offset;
    // Deliberately write a dirty non-0/1 byte when odd to verify trampoline normalization.
    uint8_t raw = (x % 2 != 0) ? 0x2A : 0x00;
    memcpy(&out_val->flag, &raw, 1);
}

int main(void) {
    int32_t offset = 10;
    // x=3 (odd) -> value=13, flag=true -> 13*2 = 26
    int32_t r1 = c_eval_pair(3, produce, &offset);
    if (r1 != 26) {
        fprintf(stderr, "r1=%d\n", r1);
        return 1;
    }
    // x=4 (even) -> value=14, flag=false -> 14+1 = 15
    int32_t r2 = c_eval_pair(4, produce, &offset);
    if (r2 != 15) {
        fprintf(stderr, "r2=%d\n", r2);
        return 2;
    }
    printf("v06_callback_pod_ret ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_returning_pod_struct() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_pod_ret.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_pod_ret",
        "--out-dir",
        dist_str,
        "--export",
        "evalPair:c_eval_pair",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_pod_ret.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_eval_pair(int32_t arg0, void (*arg1_fn)(int32_t, Pair *out_val, void *user_data), void *arg1_data);"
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
        .arg(dist.join("libv06_cb_pod_ret.a"))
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
        "v06_callback_pod_ret ok"
    );
}
