//! End-to-end C11 v0.7 test for exported functions returning `String?`
//! (`CResultPlan::NullableStringBuffer`: `0=ok`, `1=buffer_too_small`, `2=null`).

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
            "koven-c-lib-v07-optstr-ret-{prefix}-{}-{nanos}-{id}",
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
fun lookupName(code: Int): String? {
    if (code == 0) {
        return null
    }
    if (code == 1) {
        return ""
    }
    return "你好_koven"
}
"#;

const C11_HOST: &str = r#"
#include "v07_optstr_ret.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* 1. null -> rc=2, leaves *out_len untouched */
    size_t len = 12345;
    int32_t rc = c_lookup_name(0, NULL, 0, &len);
    if (rc != 2 || len != 12345) {
        fprintf(stderr, "null case failed: rc=%d len=%zu\n", rc, len);
        return 1;
    }

    /* 2. empty non-null String -> rc=0, len=0 */
    len = 99;
    rc = c_lookup_name(1, NULL, 0, &len);
    if (rc != 0 || len != 0) {
        fprintf(stderr, "empty case failed: rc=%d len=%zu\n", rc, len);
        return 2;
    }

    /* 3. UTF-8 String probe + retry */
    uint8_t buf[32];
    memset(buf, 0, sizeof(buf));
    len = 0;
    rc = c_lookup_name(2, buf, 4, &len);
    if (rc != 1 || len != 12) {
        fprintf(stderr, "probe failed: rc=%d len=%zu\n", rc, len);
        return 3;
    }

    size_t retry_len = 0;
    rc = c_lookup_name(2, buf, len, &retry_len);
    if (rc != 0 || retry_len != 12 || memcmp(buf, "你好_koven", 12) != 0) {
        fprintf(stderr, "retry failed: rc=%d len=%zu\n", rc, retry_len);
        return 4;
    }

    printf("optstr_ret:2:0:12\n");
    return 0;
}
"#;

#[test]
fn cli_v07_exported_nullable_string_return_c11() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("optstr_ret.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_optstr_ret",
        "--out-dir",
        dist_str,
        "--export",
        "lookupName:c_lookup_name",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v07_optstr_ret.h")).expect("read header");
    assert!(
        header
            .contains("returns 0=ok/1=buffer_too_small/2=null (out_len non-null; untouched on 2)"),
        "missing NullableStringBuffer contract comment:\n{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_lookup_name(int32_t arg0, uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
        ),
        "unexpected prototype:\n{header}"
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
        .arg(dist.join("libv07_optstr_ret.a"))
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
        "optstr_ret:2:0:12"
    );
}
