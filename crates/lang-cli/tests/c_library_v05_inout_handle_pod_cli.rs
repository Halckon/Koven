//! End-to-end CLI test combining C ABI v0.5 `inout String`, borrowed opaque handle,
//! and mixed `Boolean`+`Char`+`Double` `PodStructOut` return (`out_val`) in one signature.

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
            "koven-c-lib-v05-inout-hp-{prefix}-{}-{nanos}-{id}",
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

const INOUT_HANDLE_POD_SRC: &str = r#"
class Account(var balance: Double, var positive: Boolean)

value class Summary(val ok: Boolean, val grade: Char, val balance: Double)

fun openAccount(balance: Double): Account {
    return Account(balance, balance > 0.0)
}

fun summarize(inout label: String, acc: Account): Summary {
    label = label + ":sum"
    val grade = if (acc.positive) 'A' else 'F'
    return Summary(acc.positive, grade, acc.balance)
}
"#;

const C11_INOUT_HANDLE_POD_HOST: &str = r#"
#include "v05_inout_hp.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_out") == 0) {
        Koven_Account *acc = c_open_account(1.0);
        uint8_t buf[16] = "ok";
        size_t len = 2;
        (void)c_summarize(buf, sizeof(buf), &len, acc, NULL);
        Account_free(acc);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "null_handle") == 0) {
        uint8_t buf[16] = "ok";
        size_t len = 2;
        Summary out;
        (void)c_summarize(buf, sizeof(buf), &len, NULL, &out);
        return 0;
    }

    Koven_Account *acc = c_open_account(42.5);
    if (acc == NULL) {
        return 1;
    }

    // Small buffer triggers status == 1 and required length == 6 ("hi:sum")
    uint8_t small[4] = { 'h', 'i', 0, 0 };
    size_t len = 2;
    Summary s;
    memset(&s, 0, sizeof(s));
    int32_t rc = c_summarize(small, sizeof(small), &len, acc, &s);
    if (rc != 1 || len != 6 || !s.ok || s.grade != (uint32_t)'A' || fabs(s.balance - 42.5) > 1e-9) {
        fprintf(stderr, "small buffer mismatch: rc=%d len=%zu ok=%d grade=0x%x bal=%f\n", rc, len, s.ok, s.grade, s.balance);
        Account_free(acc);
        return 2;
    }

    uint8_t full[16] = "hi";
    len = 2;
    memset(&s, 0, sizeof(s));
    rc = c_summarize(full, sizeof(full), &len, acc, &s);
    if (rc != 0 || len != 6 || memcmp(full, "hi:sum", 6) != 0 || !s.ok || s.grade != (uint32_t)'A') {
        fprintf(stderr, "full buffer mismatch: rc=%d len=%zu\n", rc, len);
        Account_free(acc);
        return 3;
    }

    Account_free(acc);
    printf("c11_v05_inout_hp ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_inout_string_handle_and_mixed_pod_out() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_inout_hp.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, INOUT_HANDLE_POD_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_inout_hp",
            "--out-dir",
            dist_str,
            "--export",
            "openAccount:c_open_account",
            "--export",
            "summarize:c_summarize",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 inout+handle+pod build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_inout_hp.h")).expect("read header");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_summarize(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, const Koven_Account *arg1, Summary *out_val);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_INOUT_HANDLE_POD_HOST).expect("write host.c");

    let c_static_exe = dir.path().join("c_static");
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
        .arg(dist.join("libv05_inout_hp.a"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_ok = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_ok.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout).trim(),
        "c11_v05_inout_hp ok"
    );

    for (probe, expected_msg) in [
        ("null_out", "null out_val pointer passed to C ABI"),
        ("null_handle", "null handle passed to C ABI parameter"),
    ] {
        let abort_out = Command::new(&c_static_exe)
            .arg(probe)
            .output()
            .expect("run abort probe");
        assert!(!abort_out.status.success(), "expected abort for {probe}");
        let stderr = String::from_utf8_lossy(&abort_out.stderr);
        assert!(
            stderr.contains(expected_msg),
            "probe `{probe}` expected `{expected_msg}`, got:\n{stderr}"
        );
    }

    let c_shared_exe = dir.path().join("c_shared");
    let cc_shared = Command::new("cc")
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
        .arg("-lv05_inout_hp")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-lm")
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(cc_shared.status.success());
    let run_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c11_v05_inout_hp ok"
    );
}
