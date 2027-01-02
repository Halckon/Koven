//! End-to-end v0.8 test for nullable String view parameters (`String?`) across C11
//! static and shared libraries, including `null` with ignored ptr/len, empty `NULL+0`,
//! multi-byte UTF-8, `inout String` + `String?` param + `String?` return (`0/1/2/3`),
//! `nm -gU` export whitelist, and runtime abort probes.

use std::{
    collections::BTreeSet,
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
            "koven-c-lib-v08-opt-str-param-{prefix}-{}-{nanos}-{id}",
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

fn exported_global_symbols(path: &Path) -> BTreeSet<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(path)
            .output()
            .expect("run nm -gU")
    } else {
        Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(path)
            .output()
            .expect("run nm -g --defined-only")
    };
    assert!(
        output.status.success(),
        "nm failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut symbols = BTreeSet::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (sym_type, name) = match (parts.next(), parts.next()) {
            (Some(ty), Some(sym)) => (ty, sym),
            (Some(sym), None) => (first, sym),
            _ => continue,
        };
        if sym_type == "T" {
            let normalized = if cfg!(target_os = "macos") {
                name.strip_prefix('_').unwrap_or(name)
            } else {
                name.split("@@").next().unwrap_or(name)
            };
            symbols.insert(normalized.to_owned());
        }
    }
    symbols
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

const SOURCE_KO: &str = r#"
fun optStrLen(s: String?): Int {
    if (s != null) {
        return s.length
    }
    return -1
}

fun appendIfPresent(inout log: String, label: String?): String? {
    if (label != null) {
        log = log + ":" + label
        return "" + label
    }
    log = log + ":none"
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_str_param.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "abort-null-nonzero") == 0) {
        (void)c_opt_str_len(NULL, 3, true);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "abort-bad-utf8") == 0) {
        const uint8_t bad[2] = { 0xff, 0xfe };
        (void)c_opt_str_len(bad, 2, true);
        return 0;
    }

    /* present=false ignores ptr/len (even invalid UTF-8 pointer/len!) */
    const uint8_t bogus[2] = { 0xff, 0xfe };
    assert(c_opt_str_len(NULL, 0, false) == -1);
    assert(c_opt_str_len(bogus, 999999, false) == -1);

    /* present=true allows NULL+0 for empty string */
    assert(c_opt_str_len(NULL, 0, true) == 0);

    /* Multi-byte UTF-8 */
    const uint8_t utf8[] = "你好";
    assert(c_opt_str_len(utf8, 6, true) == 6);

    /* 0: present, both fit */
    uint8_t l0[32] = "p";
    size_t len0 = 1;
    uint8_t o0[16];
    size_t olen0 = 0;
    assert(c_append_if_present(l0, sizeof(l0), &len0, utf8, 6, true, o0, sizeof(o0), &olen0) == 0);
    assert(len0 == 8 && memcmp(l0, "p:你好", 8) == 0);
    assert(olen0 == 6 && memcmp(o0, "你好", 6) == 0);

    /* 1: present, return buffer too small */
    uint8_t l1[32] = "p";
    size_t len1 = 1;
    uint8_t o1[2];
    size_t olen1 = 0;
    assert(c_append_if_present(l1, sizeof(l1), &len1, utf8, 6, true, o1, sizeof(o1), &olen1) == 1);
    assert(len1 == 8 && memcmp(l1, "p:你好", 8) == 0);
    assert(olen1 == 6);

    /* 2: null, inout fits, out_len untouched */
    uint8_t l2[16] = "p";
    size_t len2 = 1;
    size_t olen2 = 0x5678;
    assert(c_append_if_present(l2, sizeof(l2), &len2, NULL, 0, false, NULL, 0, &olen2) == 2);
    assert(len2 == 6 && memcmp(l2, "p:none", 6) == 0);
    assert(olen2 == 0x5678);

    /* 3: null, inout too small, out_len untouched */
    uint8_t l3[2] = { 'p', 0 };
    size_t len3 = 1;
    size_t olen3 = 0x9abc;
    assert(c_append_if_present(l3, sizeof(l3), &len3, NULL, 0, false, NULL, 0, &olen3) == 3);
    assert(len3 == 6);
    assert(olen3 == 0x9abc);

    printf("c11_v08_opt_str_param ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_string_view_param_c11_static_shared_and_abort() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v08_opt_str_param.ko");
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
            "v08_opt_str_param",
            "--out-dir",
            dist_str,
            "--export",
            "optStrLen:c_opt_str_len",
            "--export",
            "appendIfPresent:c_append_if_present",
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
        .arg("-lv08_opt_str_param")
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
        "c11_v08_opt_str_param ok"
    );

    for (arg, expected_stderr) in [
        (
            "abort-null-nonzero",
            "null pointer passed with non-zero length to C ABI String parameter",
        ),
        (
            "abort-bad-utf8",
            "invalid UTF-8 passed to C ABI String parameter",
        ),
    ] {
        let abort_run = Command::new(&exe_shared)
            .arg(arg)
            .output()
            .expect("run abort probe");
        assert_aborted_with(&abort_run, arg, expected_stderr);
    }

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
        .arg(dist.join("libv08_opt_str_param.a"))
        .arg("-o")
        .arg(&exe_static)
        .output()
        .expect("compile C11 static host");
    assert!(cc_static.status.success());
    let run_static = Command::new(&exe_static).output().expect("run static host");
    assert_eq!(run_static.status.code(), Some(0));

    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libv08_opt_str_param.dylib"
    } else {
        "libv08_opt_str_param.so"
    });
    let expected_symbols: BTreeSet<String> = ["c_opt_str_len", "c_append_if_present"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        exported_global_symbols(&shared_path),
        expected_symbols,
        "shared library exported unexpected symbols"
    );
    assert_eq!(
        exported_global_symbols(&dist.join("libv08_opt_str_param.a")),
        expected_symbols,
        "static library exported unexpected symbols"
    );
}
