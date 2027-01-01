//! End-to-end CLI test for C ABI v0.6 read-only callback with `String` view parameter
//! (`R (*cb_fn)(const uint8_t *, size_t, ..., void *user_data)`), including narrow scalar
//! `signext`/`zeroext` attribute alignment after the expanded 2-slot StringView.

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
            "koven-c-lib-v06-cb-str-{prefix}-{}-{nanos}-{id}",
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

const KOVEN_SRC: &str = r#"
fun emitTag(prefix: String, code: Byte, cb: (String, Byte) -> Int): Int {
    val msg = prefix + ":ok"
    return cb(msg, code)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_str.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t visit_cb(const uint8_t *ptr, size_t len, int8_t code, void *user_data) {
    const char *expected = (const char *)user_data;
    if (len != strlen(expected) || memcmp(ptr, expected, len) != 0) {
        fprintf(stderr, "string mismatch: len=%zu\n", len);
        return -1;
    }
    return (int32_t)len * 10 + (int32_t)code;
}

int main(void) {
    const char *exp1 = "alpha:ok";
    int32_t r1 = c_emit_tag((const uint8_t *)"alpha", 5, -3, visit_cb, (void *)exp1);
    if (r1 != 77) {
        fprintf(stderr, "r1 mismatch: %d\n", r1);
        return 1;
    }

    const char *exp2 = ":ok";
    int32_t r2 = c_emit_tag(NULL, 0, 4, visit_cb, (void *)exp2);
    if (r2 != 34) {
        fprintf(stderr, "r2 mismatch: %d\n", r2);
        return 2;
    }

    const char *exp3 = "\xe4\xbd\xa0\xe5\xa5\xbd:ok";
    int32_t r3 = c_emit_tag((const uint8_t *)"\xe4\xbd\xa0\xe5\xa5\xbd", 6, 1, visit_cb, (void *)exp3);
    if (r3 != 91) {
        fprintf(stderr, "r3 mismatch: %d\n", r3);
        return 3;
    }

    printf("c11_v06_cb_str ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_with_string_view_and_signed_byte() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v06_cb_str.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, KOVEN_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v06_cb_str",
            "--out-dir",
            dist_str,
            "--export",
            "emitTag:c_emit_tag",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v06_cb_str.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_emit_tag(const uint8_t *arg0_ptr, size_t arg0_len, int8_t arg1, int32_t (*arg2_fn)(const uint8_t *, size_t, int8_t, void *user_data), void *arg2_data);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    let exe = dir.path().join("c_shared");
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
        .arg("-lv06_cb_str")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run_ok = Command::new(&exe).output().expect("run C11 shared");
    assert_eq!(
        run_ok.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout).trim(),
        "c11_v06_cb_str ok"
    );
}
