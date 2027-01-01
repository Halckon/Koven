//! End-to-end v0.7 runtime abort-probe tests for `inout String` combined with
//! nullable returns (`Int?`, `POD?`, `String?`): verifies `SIGABRT` and exact
//! runtime diagnostic on `NULL out_val`, `NULL out_len`, `NULL arg0_len`, and
//! `*arg0_len > arg0_cap`, plus a normal-call control in the same host binary.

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
            "koven-c-lib-v07-io-abort-{prefix}-{}-{nanos}-{id}",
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

fn assert_contract_abort(output: &Output, label: &str, expected_diag: &str) {
    assert!(
        !output.status.success(),
        "{label} unexpectedly exited cleanly"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(6),
            "{label} expected SIGABRT (6), got status {:?}, stderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_diag),
        "{label} missing diagnostic {expected_diag:?}, got stderr:\n{stderr}"
    );
}

const SOURCE_KO: &str = r#"
value class OptPair(val a: Int, val b: Boolean)

fun ioOptInt(inout s: String, give: Boolean): Int? {
    if (give) {
        return 7
    }
    return null
}

fun ioOptPod(inout s: String, give: Boolean): OptPair? {
    if (give) {
        return OptPair(3, true)
    }
    return null
}

fun ioOptStr(inout s: String, give: Boolean): String? {
    if (give) {
        return "ok"
    }
    return null
}
"#;

const C11_PROBE: &str = r#"
#include "v07_io_abort.h"
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) {
        return 99;
    }
    int mode = atoi(argv[1]);
    uint8_t buf[8] = "hi";
    size_t len = 2;
    if (mode == 0) {
        /* Normal-call control confirming the shared library loaded cleanly. */
        int32_t out = 0;
        if (c_io_opt_int(buf, sizeof(buf), &len, true, &out) != 0 || out != 7 || len != 2) {
            return 97;
        }
        printf("ok\n");
    } else if (mode == 1) {
        /* NULL out_val on Int? */
        (void)c_io_opt_int(buf, sizeof(buf), &len, false, NULL);
    } else if (mode == 2) {
        /* NULL out_val on POD? */
        (void)c_io_opt_pod(buf, sizeof(buf), &len, false, NULL);
    } else if (mode == 3) {
        /* NULL out_len on String? */
        (void)c_io_opt_str(buf, sizeof(buf), &len, false, NULL, 0, NULL);
    } else if (mode == 4) {
        /* NULL arg0_len */
        int32_t out = 0;
        (void)c_io_opt_int(buf, sizeof(buf), NULL, true, &out);
    } else if (mode == 5) {
        /* *arg0_len > arg0_cap */
        size_t bad_len = 16;
        int32_t out = 0;
        (void)c_io_opt_int(buf, sizeof(buf), &bad_len, true, &out);
    } else {
        return 98;
    }
    return 0;
}
"#;

#[test]
fn cli_v07_inout_nullable_runtime_abort_probes() {
    let dir = TempDir::create("probe");
    let ko = dir.path().join("v07_io_abort.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_abort",
        "--out-dir",
        dist_str,
        "--export",
        "ioOptInt:c_io_opt_int",
        "--export",
        "ioOptPod:c_io_opt_pod",
        "--export",
        "ioOptStr:c_io_opt_str",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("probe.c");
    fs::write(&host_c, C11_PROBE).expect("write probe.c");
    let exe = dir.path().join("probe");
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
        .arg("-lv07_io_abort")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile probe");
    assert!(
        cc.status.success(),
        "probe link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let normal = Command::new(&exe).arg("0").output().expect("run probe 0");
    assert_eq!(
        normal.status.code(),
        Some(0),
        "normal-call control failed:\n{}",
        String::from_utf8_lossy(&normal.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&normal.stdout).trim(), "ok");

    for (mode, expected_diag) in [
        (
            "1",
            "null out_val pointer passed to C ABI nullable scalar return",
        ),
        (
            "2",
            "null out_val pointer passed to C ABI nullable scalar return",
        ),
        ("3", "null out_len pointer passed to C ABI String return"),
        (
            "4",
            "null len pointer passed to C ABI inout String parameter",
        ),
        (
            "5",
            "inout String length exceeds buffer capacity in C ABI parameter",
        ),
    ] {
        let run = Command::new(&exe).arg(mode).output().expect("run probe");
        assert_contract_abort(&run, &format!("probe mode {mode}"), expected_diag);
    }
}
