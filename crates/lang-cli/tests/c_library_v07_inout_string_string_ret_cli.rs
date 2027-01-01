//! End-to-end v0.7 test for `inout String` combined with non-nullable `String` return
//! (`CResultPlan::StringBuffer`), verifying all four capacity combinations:
//! both fit (`0`), inout too small (`1`), return too small (`1`), and both too small (`1`).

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
            "koven-c-lib-v07-io-str-{prefix}-{}-{nanos}-{id}",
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
fun stamp(inout s: String, tag: String): String {
    val ret = s + "=>" + tag
    s = s + "[" + tag + "]"
    return ret
}
"#;

const C11_HOST: &str = r#"
#include "v07_io_str.h"
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* 1) Both fit -> 0 */
    uint8_t io0[32] = "hi";
    size_t io0_len = 2;
    uint8_t out0[32];
    size_t out0_len = 0;
    const uint8_t tag[] = "你好";
    size_t tag_len = sizeof(tag) - 1;
    assert(c_stamp(io0, sizeof(io0), &io0_len, tag, tag_len, out0, sizeof(out0), &out0_len) == 0);
    assert(io0_len == 2 + 1 + tag_len + 1);
    assert(memcmp(io0, "hi[你好]", io0_len) == 0);
    assert(out0_len == 2 + 2 + tag_len);
    assert(memcmp(out0, "hi=>你好", out0_len) == 0);

    /* 2) inout too small, return fits -> 1 */
    uint8_t io1[2] = { 'h', 'i' };
    size_t io1_len = 2;
    uint8_t out1[32];
    size_t out1_len = 0;
    assert(c_stamp(io1, sizeof(io1), &io1_len, tag, tag_len, out1, sizeof(out1), &out1_len) == 1);
    assert(io1_len == 2 + 1 + tag_len + 1);
    assert(out1_len == 2 + 2 + tag_len);
    assert(memcmp(out1, "hi=>你好", out1_len) == 0);

    /* 3) inout fits, return too small -> 1 */
    uint8_t io2[32] = "hi";
    size_t io2_len = 2;
    uint8_t out2[2];
    size_t out2_len = 0;
    assert(c_stamp(io2, sizeof(io2), &io2_len, tag, tag_len, out2, sizeof(out2), &out2_len) == 1);
    assert(io2_len == 2 + 1 + tag_len + 1);
    assert(memcmp(io2, "hi[你好]", io2_len) == 0);
    assert(out2_len == 2 + 2 + tag_len);

    /* 4) Both too small -> 1, both lengths exact for single retry */
    size_t io3_len = 0;
    size_t out3_len = 0;
    assert(c_stamp(NULL, 0, &io3_len, tag, tag_len, NULL, 0, &out3_len) == 1);
    assert(io3_len == 1 + tag_len + 1);
    assert(out3_len == 2 + tag_len);

    printf("c11_v07_io_str ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_with_string_return() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v07_io_str.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_str",
        "--out-dir",
        dist_str,
        "--export",
        "stamp:c_stamp",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v07_io_str.h")).expect("read header");
    assert!(
        header.contains("returns 0=ok/1=buffer_too_small (out_len non-null)"),
        "{header}"
    );
    let occurrences = header.matches("returns 0=ok/1=buffer_too_small").count();
    assert_eq!(occurrences, 1, "must not duplicate contract:\n{header}");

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
        .arg("-lv07_io_str")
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
        "c11_v07_io_str ok"
    );
}
