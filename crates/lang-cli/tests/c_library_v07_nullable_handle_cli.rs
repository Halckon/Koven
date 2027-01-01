//! End-to-end v0.7 test for nullable opaque handle (`T?`) parameters and returns
//! across C11 static and shared libraries, including `inout String` + `T?` (`0/1/2/3`
//! bitmask status codes), `nm -gU` export whitelist checks, and `NULL out_val` abort probe.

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
            "koven-c-lib-v07-opt-handle-{prefix}-{}-{nanos}-{id}",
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
class BoxedVal(var value: Int)

fun maybeNewBox(v: Int): BoxedVal? {
    if (v < 0) {
        return null
    }
    return BoxedVal(v)
}

fun readOptBox(b: BoxedVal?): Int {
    if (b != null) {
        return b.value
    }
    return -99
}

fun logAndMaybeBox(inout log: String, v: Int): BoxedVal? {
    if (v < 0) {
        log = log + ":null"
        return null
    }
    log = log + ":some"
    return BoxedVal(v * 2)
}
"#;

const C11_HOST: &str = r#"
#include "v07_opt_handle.h"
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "abort-null-out") == 0) {
        uint8_t buf[16] = "x";
        size_t len = 1;
        (void)c_log_and_maybe_box(buf, sizeof(buf), &len, 3, NULL);
        return 0;
    }

    /* Standalone nullable handle return + nullable handle param */
    assert(c_maybe_new_box(-5) == NULL);
    assert(c_read_opt_box(NULL) == -99);

    Koven_BoxedVal *b = c_maybe_new_box(21);
    assert(b != NULL);
    assert(c_read_opt_box(b) == 21);
    BoxedVal_free(b);
    BoxedVal_free(NULL);

    /* 0: present, inout fits */
    uint8_t l0[16] = "a";
    size_t len0 = 1;
    Koven_BoxedVal *out0 = NULL;
    assert(c_log_and_maybe_box(l0, sizeof(l0), &len0, 10, &out0) == 0);
    assert(len0 == 6 && memcmp(l0, "a:some", 6) == 0);
    assert(out0 != NULL && c_read_opt_box(out0) == 20);
    BoxedVal_free(out0);

    /* 1: present, inout too small (caller MUST still release out1!) */
    uint8_t l1[2] = { 'a', 0 };
    size_t len1 = 1;
    Koven_BoxedVal *out1 = NULL;
    assert(c_log_and_maybe_box(l1, sizeof(l1), &len1, 15, &out1) == 1);
    assert(len1 == 6);
    assert(out1 != NULL && c_read_opt_box(out1) == 30);
    BoxedVal_free(out1);

    /* 2: null, inout fits, out_val untouched */
    uint8_t l2[16] = "a";
    size_t len2 = 1;
    Koven_BoxedVal *sentinel = (Koven_BoxedVal *)(uintptr_t)0x1234;
    Koven_BoxedVal *out2 = sentinel;
    assert(c_log_and_maybe_box(l2, sizeof(l2), &len2, -1, &out2) == 2);
    assert(len2 == 6 && memcmp(l2, "a:null", 6) == 0);
    assert(out2 == sentinel);

    /* 3: null, inout too small, out_val untouched */
    uint8_t l3[2] = { 'a', 0 };
    size_t len3 = 1;
    Koven_BoxedVal *out3 = sentinel;
    assert(c_log_and_maybe_box(l3, sizeof(l3), &len3, -1, &out3) == 3);
    assert(len3 == 6);
    assert(out3 == sentinel);

    printf("c11_v07_opt_handle ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_nullable_opaque_handle_c11_static_shared_and_abort() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v07_opt_handle.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            kind,
            "--lib-name",
            "v07_opt_handle",
            "--out-dir",
            dist_str,
            "--export",
            "maybeNewBox:c_maybe_new_box",
            "--export",
            "readOptBox:c_read_opt_box",
            "--export",
            "logAndMaybeBox:c_log_and_maybe_box",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");

    let exe_shared = dir.path().join("host_shared");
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
        .arg("-lv07_opt_handle")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_shared)
        .output()
        .expect("compile C11 shared host");
    assert!(
        cc.status.success(),
        "C11 shared link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe_shared).output().expect("run shared host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "shared run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_opt_handle ok"
    );

    let abort_run = Command::new(&exe_shared)
        .arg("abort-null-out")
        .output()
        .expect("run abort probe");
    assert!(
        !abort_run.status.success(),
        "expected abort on NULL out_val pointer"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            abort_run.status.signal(),
            Some(6),
            "expected SIGABRT (6) on NULL out_val pointer, got status {:?}, stderr:\n{}",
            abort_run.status,
            String::from_utf8_lossy(&abort_run.stderr)
        );
    }
    let abort_stderr = String::from_utf8_lossy(&abort_run.stderr);
    let expected_diag = "null out_val pointer passed to C ABI scalar return";
    assert!(
        abort_stderr.contains(expected_diag),
        "missing diagnostic {expected_diag:?}, got stderr:\n{abort_stderr}"
    );

    let exe_static = dir.path().join("host_static");
    let cc_static = Command::new("cc")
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
        .arg(dist.join("libv07_opt_handle.a"))
        .arg("-o")
        .arg(&exe_static)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static host");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v07_opt_handle ok"
    );

    #[cfg(target_os = "macos")]
    {
        let nm = Command::new("nm")
            .args(["-gU"])
            .arg(dist.join("libv07_opt_handle.dylib"))
            .output()
            .expect("nm -gU");
        assert!(nm.status.success());
        let syms = String::from_utf8_lossy(&nm.stdout);
        for expected in [
            "_BoxedVal_free",
            "_c_maybe_new_box",
            "_c_read_opt_box",
            "_c_log_and_maybe_box",
        ] {
            assert!(syms.contains(expected), "missing {expected} in:\n{syms}");
        }
        assert!(!syms.contains("koven_"), "internal symbol leak:\n{syms}");
    }
}
