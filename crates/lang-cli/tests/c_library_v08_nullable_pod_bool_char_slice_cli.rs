//! End-to-end v0.8 test for `List<FlagChar>?` (nullable POD slice containing
//! both `Boolean` and `Char` fields) in C11 and C++17, including `present=false`
//! ignoring bogus bytes, `NULL+0+true`, and nested field abort probes.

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
            "koven-c-lib-v08-opt-flagchar-{prefix}-{}-{nanos}-{id}",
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

const SOURCE_KO: &str = r#"
value class FlagChar(val active: Boolean, val ch: Char)

fun countActiveFlags(items: List<FlagChar>?): Int {
    if (items != null) {
        var count = 0
        for (it in items) {
            if (it.active) {
                count = count + 1
            }
        }
        return count
    }
    return -1
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_flagchar.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "abort-bool") == 0) {
        FlagChar bad = { false, 'A' };
        uint8_t *raw = (uint8_t *)&bad;
        raw[0] = 2;
        (void)c_count_active_flags(&bad, 1, true);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "abort-char") == 0) {
        FlagChar bad = { true, 0xD800 };
        (void)c_count_active_flags(&bad, 1, true);
        return 0;
    }

    /* present=false ignores bogus bytes */
    uint8_t bogus[sizeof(FlagChar)];
    memset(bogus, 0xff, sizeof(bogus));
    assert(c_count_active_flags((const FlagChar *)bogus, 1, false) == -1);
    assert(c_count_active_flags(NULL, 0, false) == -1);

    /* present=true allows NULL+0 */
    assert(c_count_active_flags(NULL, 0, true) == 0);

    FlagChar items[] = {
        { true, 'A' },
        { false, 0x4F60 },
        { true, 0x1F600 },
    };
    assert(c_count_active_flags(items, 3, true) == 2);

    printf("c11_v08_opt_flagchar ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v08_opt_flagchar.h"
#include <cassert>
#include <iostream>
#include <vector>

int main() {
    std::vector<FlagChar> items = { { true, 'x' }, { true, 'y' }, { false, 'z' } };
    assert(c_count_active_flags(nullptr, 0, false) == -1);
    assert(c_count_active_flags(nullptr, 0, true) == 0);
    assert(c_count_active_flags(items.data(), items.size(), true) == 2);
    std::cout << "cpp17_v08_opt_flagchar ok\n";
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_pod_bool_char_slice_c11_and_cpp17() {
    let dir = TempDir::create("both");
    let ko = dir.path().join("v08_opt_flagchar.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_opt_flagchar",
        "--out-dir",
        dist_str,
        "--export",
        "countActiveFlags:c_count_active_flags",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v08_opt_flagchar.h")).expect("read header");
    assert!(
        header.contains(
            "arg0 nullable aligned FlagChar slice (present=false => null; present=true allows NULL+0, Unicode, bool bytes must be 0/1)"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe_c = dir.path().join("host_c");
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
        .arg("-lv08_opt_flagchar")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v08_opt_flagchar ok"
    );

    for (probe, expected_stderr) in [
        (
            "abort-bool",
            "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
        ),
        (
            "abort-char",
            "invalid Unicode scalar value passed to C ABI Char parameter",
        ),
    ] {
        let abort_run = Command::new(&exe_c).arg(probe).output().expect("run probe");
        assert_aborted_with(&abort_run, probe, expected_stderr);
    }

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe_cpp = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv08_opt_flagchar")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v08_opt_flagchar ok"
    );
}
