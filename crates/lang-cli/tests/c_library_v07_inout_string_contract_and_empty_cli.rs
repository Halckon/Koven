//! End-to-end C11 v0.7 test asserting the `inout String` + opaque handle
//! ownership contract comment in the generated header and verifying empty
//! `String` (`NULL + 0` / empty buffer) plus `buffer_too_small` retry semantics.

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
            "koven-c-lib-v07-iostr-contract-{prefix}-{}-{nanos}-{id}",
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
class Badge(val count: Int)

fun appendBadge(inout s: String, suffix: String): Badge {
    s = s + suffix
    return Badge(s.length)
}

fun badgeCount(b: Badge): Int {
    return b.count
}

fun appendLen(inout s: String, suffix: String): Int {
    s = s + suffix
    return s.length
}
"#;

const C11_HOST: &str = r#"
#include "v07_iostr_contract.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* 1. Empty inout String (NULL + 0) + empty suffix -> returns 0 with len 0 */
    size_t len = 0;
    int32_t out_len = -1;
    int32_t rc = c_append_len(NULL, 0, &len, NULL, 0, &out_len);
    if (rc != 0 || len != 0 || out_len != 0) {
        fprintf(stderr, "empty->empty failed: rc=%d len=%zu out=%d\n", rc, len, out_len);
        return 1;
    }

    /* 2. Empty inout String (NULL + 0) + non-empty suffix -> rc=1 with required len */
    const uint8_t *suf = (const uint8_t *)"ok!";
    len = 0;
    out_len = -1;
    rc = c_append_len(NULL, 0, &len, suf, 3, &out_len);
    if (rc != 1 || len != 3 || out_len != 3) {
        fprintf(stderr, "empty->grow probe failed: rc=%d len=%zu out=%d\n", rc, len, out_len);
        return 2;
    }

    /* 3. Retry with exact capacity */
    uint8_t buf[8];
    memset(buf, 0, sizeof(buf));
    len = 0;
    rc = c_append_len(buf, 3, &len, suf, 3, &out_len);
    if (rc != 0 || len != 3 || out_len != 3 || memcmp(buf, "ok!", 3) != 0) {
        fprintf(stderr, "empty->grow retry failed: rc=%d len=%zu out=%d\n", rc, len, out_len);
        return 3;
    }

    /* 4. inout String + opaque handle: rc=1 still writes owned handle that caller frees */
    Koven_Badge *b = NULL;
    len = 0;
    rc = c_append_badge(NULL, 0, &len, suf, 3, &b);
    if (rc != 1 || len != 3 || b == NULL || c_badge_count(b) != 3) {
        fprintf(stderr, "badge probe failed: rc=%d len=%zu b=%p\n", rc, len, (void *)b);
        return 4;
    }
    Badge_free(b);
    b = NULL;

    len = 0;
    rc = c_append_badge(buf, 3, &len, suf, 3, &b);
    if (rc != 0 || len != 3 || b == NULL || c_badge_count(b) != 3 || memcmp(buf, "ok!", 3) != 0) {
        fprintf(stderr, "badge retry failed: rc=%d len=%zu\n", rc, len);
        return 5;
    }
    Badge_free(b);

    printf("iostr_contract:0:3:3\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_contract_comment_and_empty_roundtrip() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("iostr_contract.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_iostr_contract",
        "--out-dir",
        dist_str,
        "--export",
        "appendBadge:c_append_badge",
        "--export",
        "badgeCount:c_badge_count",
        "--export",
        "appendLen:c_append_len",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v07_iostr_contract.h")).expect("read header");
    assert!(
        header.contains(
            "writes non-null out_val (even on 1=buffer_too_small; caller must release); returns 0=ok/1=buffer_too_small; returns owned handle; release with Badge_free"
        ),
        "missing updated handle ownership contract in header:\n{header}"
    );
    assert!(
        header.contains("writes non-null out_val; returns 0=ok/1=buffer_too_small"),
        "direct Int inout String contract should remain unchanged:\n{header}"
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
        .arg(dist.join("libv07_iostr_contract.a"))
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
        "iostr_contract:0:3:3"
    );
}
