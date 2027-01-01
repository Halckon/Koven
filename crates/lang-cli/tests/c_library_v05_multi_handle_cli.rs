//! End-to-end CLI tests for multiple independent opaque resource handles in one C ABI v0.5 library:
//! - Emits distinct `Koven_Account`/`Account_free` and `Koven_AuditLog`/`AuditLog_free`
//! - Single exported function borrows `const Koven_Account *` and mutates `Koven_AuditLog **`
//! - Verifies exact shared-library exported symbol whitelist via `nm`.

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
            "koven-c-lib-v05-multi-handle-{prefix}-{}-{nanos}-{id}",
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

const MULTI_HANDLE_KOVEN_SRC: &str = r#"
class Account(var balance: Long)
class AuditLog(var entries: Int, var lastBalance: Long)

fun newAccount(initial: Long): Account {
    return Account(initial)
}

fun newAuditLog(): AuditLog {
    return AuditLog(0, 0L)
}

fun snapshot(acc: Account, inout log: AuditLog): Int {
    log.entries = log.entries + 1
    log.lastBalance = acc.balance
    return log.entries
}

fun deposit(inout acc: Account, amount: Long) {
    acc.balance = acc.balance + amount
}

fun lastSnapshot(log: AuditLog): Long {
    return log.lastBalance
}
"#;

const C11_MULTI_HANDLE_HOST: &str = r#"
#include "v05_multi_handle.h"
#include <stdint.h>
#include <stdio.h>

int main(void) {
    Account_free(NULL);
    AuditLog_free(NULL);

    Koven_Account *acc = c_new_account(100);
    Koven_AuditLog *log = c_new_audit_log();
    if (acc == NULL || log == NULL) {
        fprintf(stderr, "handle creation returned NULL\n");
        Account_free(acc);
        AuditLog_free(log);
        return 1;
    }

    if (c_snapshot(acc, &log) != 1 || c_last_snapshot(log) != 100) {
        fprintf(stderr, "first snapshot mismatch\n");
        Account_free(acc);
        AuditLog_free(log);
        return 2;
    }

    c_deposit(&acc, 250);
    if (c_snapshot(acc, &log) != 2 || c_last_snapshot(log) != 350) {
        fprintf(stderr, "second snapshot mismatch\n");
        Account_free(acc);
        AuditLog_free(log);
        return 3;
    }

    // Independent teardown order
    Account_free(acc);
    if (c_last_snapshot(log) != 350) {
        fprintf(stderr, "audit log corrupted after freeing account\n");
        AuditLog_free(log);
        return 4;
    }
    AuditLog_free(log);

    printf("c11_v05_multi_handle ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_multiple_opaque_handles_and_symbol_whitelist() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_multi_handle.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, MULTI_HANDLE_KOVEN_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_multi_handle",
            "--out-dir",
            dist_str,
            "--export",
            "newAccount:c_new_account",
            "--export",
            "newAuditLog:c_new_audit_log",
            "--export",
            "snapshot:c_snapshot",
            "--export",
            "deposit:c_deposit",
            "--export",
            "lastSnapshot:c_last_snapshot",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} multi-handle build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_multi_handle.h")).expect("read header");
    for expected in [
        "typedef struct Koven_Account Koven_Account;",
        "typedef struct Koven_AuditLog Koven_AuditLog;",
        "KOVEN_API void Account_free(Koven_Account *handle);",
        "KOVEN_API void AuditLog_free(Koven_AuditLog *handle);",
        "KOVEN_API int32_t c_snapshot(const Koven_Account *arg0, Koven_AuditLog **arg1);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_MULTI_HANDLE_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_multi_handle.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(cc_static.status.success());
    let run_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v05_multi_handle ok"
    );

    let shared_ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let shared_lib = dist.join(format!("libv05_multi_handle.{shared_ext}"));
    let nm_args: &[&str] = if cfg!(target_os = "macos") {
        &["-gU", "-j"]
    } else {
        &["-D", "--defined-only", "--format=posix"]
    };
    if let Ok(nm_out) = Command::new("nm").args(nm_args).arg(&shared_lib).output() {
        assert!(
            nm_out.status.success(),
            "nm failed for {}:\n{}",
            shared_lib.display(),
            String::from_utf8_lossy(&nm_out.stderr)
        );
        let stdout = String::from_utf8_lossy(&nm_out.stdout);
        let mut exported: Vec<String> = stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let raw = parts.next()?;
                if !cfg!(target_os = "macos") && parts.next() != Some("T") {
                    return None;
                }
                let no_ver = raw.split('@').next().unwrap_or(raw);
                let normalized = if cfg!(target_os = "macos") {
                    no_ver.strip_prefix('_').unwrap_or(no_ver)
                } else {
                    no_ver
                };
                (!normalized.is_empty()).then(|| normalized.to_owned())
            })
            .collect();
        exported.sort();
        exported.dedup();
        assert_eq!(
            exported,
            vec![
                "Account_free",
                "AuditLog_free",
                "c_deposit",
                "c_last_snapshot",
                "c_new_account",
                "c_new_audit_log",
                "c_snapshot",
            ],
            "unexpected exported symbol set:\n{stdout}"
        );
    }
}
