//! End-to-end CLI tests for C ABI v0.6 `inout String` + opaque handle return
//! (`int32_t fn(..., uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len, Koven_T **out_val)`).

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
            "koven-c-lib-v06-inout-handle-{prefix}-{}-{nanos}-{id}",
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
class Session(var id: Int)

fun openSession(inout label: String, seed: Int): Session {
    label = label + "-ok"
    return Session(seed + 10)
}

fun sessionId(s: Session): Int {
    return s.id
}
"#;

const C11_HOST: &str = r#"
#include "v06_inout_handle.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_out") == 0) {
        uint8_t buf[16] = "abc";
        size_t len = 3;
        (void)c_open_session(buf, sizeof(buf), &len, 1, NULL);
        return 0;
    }

    // 1. Happy path: buffer fits updated label and returns owned Session handle
    uint8_t buf[32];
    memcpy(buf, "sess", 4);
    size_t len = 4;
    Koven_Session *s1 = NULL;
    int32_t st = c_open_session(buf, sizeof(buf), &len, 7, &s1);
    if (st != 0 || len != 7 || memcmp(buf, "sess-ok", 7) != 0 || s1 == NULL) {
        fprintf(stderr, "happy path mismatch: st=%d len=%zu s1=%p\n", st, len, (void *)s1);
        return 1;
    }
    if (c_session_id(s1) != 17) {
        fprintf(stderr, "session_id mismatch: %d\n", c_session_id(s1));
        return 2;
    }
    Session_free(s1);

    // 2. Buffer too small: status=1, *len updated to needed bytes, handle still owned by caller
    uint8_t tiny[4] = { 't', 'e', 's', 't' };
    size_t tiny_len = 4;
    Koven_Session *s2 = NULL;
    int32_t st2 = c_open_session(tiny, sizeof(tiny), &tiny_len, 32, &s2);
    if (st2 != 1 || tiny_len != 7 || s2 == NULL) {
        fprintf(stderr, "small buffer mismatch: st=%d len=%zu s2=%p\n", st2, tiny_len, (void *)s2);
        return 3;
    }
    if (c_session_id(s2) != 42) {
        fprintf(stderr, "s2 id mismatch: %d\n", c_session_id(s2));
        return 4;
    }
    Session_free(s2);

    printf("c11_v06_inout_handle ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_inout_string_returning_opaque_handle() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v06_inout_handle.ko");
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
            "v06_inout_handle",
            "--out-dir",
            dist_str,
            "--export",
            "openSession:c_open_session",
            "--export",
            "sessionId:c_session_id",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v06_inout_handle.h")).expect("read header");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_open_session(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, int32_t arg1, Koven_Session **out_val);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    let exe = dir.path().join("c_static");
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
        .arg(dist.join("libv06_inout_handle.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run_ok = Command::new(&exe).output().expect("run C11 static");
    assert_eq!(
        run_ok.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout).trim(),
        "c11_v06_inout_handle ok"
    );

    let null_out = Command::new(&exe)
        .arg("null_out")
        .output()
        .expect("run null_out probe");
    assert!(!null_out.status.success(), "expected abort for null_out");
    let stderr = String::from_utf8_lossy(&null_out.stderr);
    assert!(
        stderr.contains("null out_val pointer"),
        "unexpected stderr:\n{stderr}"
    );
}
