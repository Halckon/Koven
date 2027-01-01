//! End-to-end C11 v0.7 test for a synchronous `String`-returning callback
//! exercising multi-byte UTF-8, empty strings, and 2-stage `buffer_too_small` retry.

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
            "koven-c-lib-v07-cbstr-{prefix}-{}-{nanos}-{id}",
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
fun fetchLen(mode: Int, cb: (Int) -> String): Int {
    val s = cb(mode)
    return s.length
}
"#;

const C11_HOST: &str = r#"
#include "v07_cb_utf8.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t utf8_cb(int32_t mode, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *ud) {
    (void)ud;
    const char *src = "";
    if (mode == 1) {
        src = "hello";
    } else if (mode == 2) {
        /* 3-byte CJK chars (6 bytes) + 4-byte rocket (4 bytes) = 10 UTF-8 bytes */
        src = "\xE4\xB8\xAD\xE6\x96\x87\xF0\x9F\x9A\x80";
    } else if (mode == 3) {
        /* Long ASCII string forcing 2-stage buffer_too_small retry */
        src = "abcdefghijklmnopqrstuvwxyz0123456789_koven_c_abi_v07_retry_payload_1234567890";
    }
    size_t n = strlen(src);
    *out_len = n;
    if (n > out_cap) {
        return 1;
    }
    if (n > 0) {
        memcpy(out_ptr, src, n);
    }
    return 0;
}

int main(void) {
    int32_t l0 = c_fetch_len(0, utf8_cb, NULL);
    int32_t l1 = c_fetch_len(1, utf8_cb, NULL);
    int32_t l2 = c_fetch_len(2, utf8_cb, NULL);
    int32_t l3 = c_fetch_len(3, utf8_cb, NULL);
    if (l0 != 0 || l1 != 5 || l2 != 10 || l3 != 77) {
        fprintf(stderr, "unexpected: %d %d %d %d\n", l0, l1, l2, l3);
        return 1;
    }
    printf("cb_utf8:%d:%d:%d:%d\n", l0, l1, l2, l3);
    return 0;
}
"#;

#[test]
fn cli_v07_callback_string_utf8_and_buffer_retry() {
    let dir = TempDir::create("utf8");
    let ko = dir.path().join("cb_utf8.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_cb_utf8",
        "--out-dir",
        dist_str,
        "--export",
        "fetchLen:c_fetch_len",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let c_src = dir.path().join("host.c");
    fs::write(&c_src, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&c_src)
        .arg(dist.join("libv07_cb_utf8.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11");
    assert!(
        cc.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "cb_utf8:0:5:10:77"
    );
}
