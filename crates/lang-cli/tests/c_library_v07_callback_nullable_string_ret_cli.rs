//! End-to-end C11 v0.7 test for synchronous borrowed callbacks returning `String?`
//! using the 2-stage UTF-8 out-buffer protocol (`0=ok`, `1=buffer_too_small`, `2=null`).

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
            "koven-c-lib-v07-cb-optstr-{prefix}-{}-{nanos}-{id}",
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
fun resolveLabel(code: Int, f: (Int) -> String?): String {
    val label = f(code)
    if (label == null) {
        return "none"
    }
    return label
}
"#;

const C11_HOST: &str = r#"
#include "v07_cb_optstr.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t label_cb(int32_t code, uint8_t *out_ptr, size_t out_cap,
                        size_t *out_len, void *user_data) {
    int *calls = (int *)user_data;
    (*calls)++;
    if (code == 0) {
        /* Return null without even needing to set *out_len */
        *out_len = 999999999;
        return 2;
    }
    if (code == 1) {
        /* Empty non-null String */
        *out_len = 0;
        return 0;
    }
    const char *msg = "koven_你好";
    size_t n = strlen(msg);
    *out_len = n;
    if (out_cap < n) {
        return 1;
    }
    memcpy(out_ptr, msg, n);
    return 0;
}

static int fetch(int32_t code, char *dst, size_t cap, int *calls) {
    size_t out_len = 0;
    int32_t rc = c_resolve_label(code, label_cb, calls, (uint8_t *)dst, cap, &out_len);
    if (rc != 0 || out_len >= cap) {
        return -1;
    }
    dst[out_len] = '\0';
    return (int)out_len;
}

int main(void) {
    int calls = 0;
    char buf[64];

    int l0 = fetch(0, buf, sizeof(buf), &calls);
    if (l0 != 4 || strcmp(buf, "none") != 0 || calls != 1) {
        fprintf(stderr, "null case failed: l0=%d buf=%s calls=%d\n", l0, buf, calls);
        return 1;
    }

    int l1 = fetch(1, buf, sizeof(buf), &calls);
    if (l1 != 0 || strcmp(buf, "") != 0 || calls != 2) {
        fprintf(stderr, "empty case failed: l1=%d buf=%s calls=%d\n", l1, buf, calls);
        return 2;
    }

    int l2 = fetch(2, buf, sizeof(buf), &calls);
    if (l2 != 12 || strcmp(buf, "koven_你好") != 0 || calls != 4) {
        fprintf(stderr, "utf8 case failed: l2=%d buf=%s calls=%d\n", l2, buf, calls);
        return 3;
    }

    printf("cb_optstr:%d:%d:%d:%d\n", l0, l1, l2, calls);
    return 0;
}
"#;

#[test]
fn cli_v07_callback_returning_nullable_string_c11() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("cb_optstr.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_cb_optstr",
        "--out-dir",
        dist_str,
        "--export",
        "resolveLabel:c_resolve_label",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v07_cb_optstr.h")).expect("read header");
    assert!(
        header.contains("2-stage nullable UTF-8 out buffer, 0=ok/1=buffer_too_small/2=null"),
        "missing nullable String callback contract in header:\n{header}"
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
        .arg(dist.join("libv07_cb_optstr.a"))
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
        "cb_optstr:4:0:12:4"
    );
}
