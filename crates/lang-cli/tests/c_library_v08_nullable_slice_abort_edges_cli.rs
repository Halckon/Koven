//! Negative CLI compile-rejection tests and edge-case abort probes for v0.8
//! nullable slice views and nullable String views.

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
            "koven-c-lib-v08-opt-edges-{prefix}-{}-{nanos}-{id}",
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

fn assert_aborted_with(output: &Output, label: &str, expected_stderr: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(6),
            "expected SIGABRT for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(not(unix))]
    {
        assert!(
            !output.status.success(),
            "expected abort for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_stderr),
        "expected stderr containing {expected_stderr:?} for {label}, got:\n{stderr}"
    );
}

#[test]
fn cli_v08_rejects_inout_nullable_string_and_slices() {
    let dir = TempDir::create("reject");
    let cases = [
        (
            "inout_opt_str",
            "fun bad(inout s: String?) { s = null }\n",
            "inout nullable String parameters",
        ),
        (
            "inout_opt_int_slice",
            "fun bad(inout xs: List<Int>?) { xs = null }\n",
            "inout nullable sequence parameters",
        ),
        (
            "inout_opt_pod_slice",
            "value class P(val x: Int)\nfun bad(inout xs: List<P>?) { xs = null }\n",
            "inout nullable sequence parameters",
        ),
    ];

    for (name, src, expected_substr) in cases {
        let ko = dir.path().join(format!("{name}.ko"));
        fs::write(&ko, src).expect("write source");
        let dist = dir.path().join(format!("dist_{name}"));
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            "shared",
            "--lib-name",
            name,
            "--out-dir",
            dist.to_str().unwrap(),
            "--export",
            "bad:c_bad",
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "{name} should have been rejected"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_substr),
            "{name}: expected {expected_substr:?} in stderr:\n{stderr}"
        );
    }
}

#[test]
fn cli_v08_nullable_slice_edge_aborts() {
    let dir = TempDir::create("abort");
    let ko = dir.path().join("v08_edges.ko");
    fs::write(
        &ko,
        r#"
value class Pair(val a: Double, val b: Double)

fun optCharCount(xs: List<Char>?): Int {
    if (xs != null) {
        var n = 0
        for (_ in xs) {
            n = n + 1
        }
        return n
    }
    return -1
}

fun optBoolCount(xs: List<Boolean>?): Int {
    if (xs != null) {
        var n = 0
        for (v in xs) {
            if (v) { n = n + 1 }
        }
        return n
    }
    return -1
}

fun optPairCount(xs: List<Pair>?): Int {
    if (xs != null) {
        var n = 0
        for (_ in xs) {
            n = n + 1
        }
        return n
    }
    return -1
}
"#,
    )
    .expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_edges",
        "--out-dir",
        dist_str,
        "--export",
        "optCharCount:c_opt_char_count",
        "--export",
        "optBoolCount:c_opt_bool_count",
        "--export",
        "optPairCount:c_opt_pair_count",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        r#"
#include "v08_edges.h"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    if (strcmp(argv[1], "char-over-max") == 0) {
        uint32_t bad[1] = { 0x110000 };
        (void)c_opt_char_count(bad, 1, true);
        return 0;
    }
    if (strcmp(argv[1], "char-low-surrogate") == 0) {
        uint32_t bad[1] = { 0xDC00 };
        (void)c_opt_char_count(bad, 1, true);
        return 0;
    }
    if (strcmp(argv[1], "bool-ff") == 0) {
        uint8_t bad[1] = { 0xff };
        (void)c_opt_bool_count((const bool *)bad, 1, true);
        return 0;
    }
    if (strcmp(argv[1], "pair-misaligned") == 0) {
        _Alignas(Pair) uint8_t buf[32] = { 0 };
        (void)c_opt_pair_count((const Pair *)(buf + 4), 1, true);
        return 0;
    }
    return 3;
}
"#,
    )
    .expect("write host.c");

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
        .arg("-lv08_edges")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    for (probe, expected_stderr) in [
        (
            "char-over-max",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "char-low-surrogate",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
        (
            "bool-ff",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "pair-misaligned",
            "misaligned pointer passed to C ABI sequence parameter",
        ),
    ] {
        let run = Command::new(&exe).arg(probe).output().expect("run probe");
        assert_aborted_with(&run, probe, expected_stderr);
    }
}
