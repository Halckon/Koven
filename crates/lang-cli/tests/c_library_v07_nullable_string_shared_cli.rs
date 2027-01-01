//! End-to-end v0.7 shared-library test for `String?` return + `String?` callback
//! whitelist hygiene (`nm`), `inout String` -> `String?` status codes (`0`/`1`/`2`/`3`),
//! and compile-time rejection of `inout String` -> non-nullable `String`.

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
            "koven-c-lib-v07-optstr-sh-{prefix}-{}-{nanos}-{id}",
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
fun resolveOpt(code: Int, f: (Int) -> String?): String? {
    return f(code)
}

fun inoutOpt(inout s: String, emit: Boolean): String? {
    s = s + ":ok"
    if (emit) {
        return "你好"
    }
    return null
}

fun badInoutStr(inout s: String): String {
    s = s + "!"
    return "nope"
}
"#;

const C11_HOST: &str = r#"
#include "v07_optstr_sh.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* status 0: inout fits + return fits */
    uint8_t io0[16];
    memcpy(io0, "hi", 2);
    size_t io0_len = 2;
    uint8_t out0[16];
    size_t out0_len = 99;
    int32_t st0 = c_inout_opt(io0, sizeof(io0), &io0_len, true, out0, sizeof(out0), &out0_len);
    assert(st0 == 0);
    assert(io0_len == 5 && memcmp(io0, "hi:ok", 5) == 0);
    assert(out0_len == 6 && memcmp(out0, "你好", 6) == 0);

    /* status 1: return buffer too small (inout fits) */
    uint8_t io1[16];
    memcpy(io1, "ab", 2);
    size_t io1_len = 2;
    uint8_t out1[2];
    size_t out1_len = 0;
    int32_t st1 = c_inout_opt(io1, sizeof(io1), &io1_len, true, out1, sizeof(out1), &out1_len);
    assert(st1 == 1);
    assert(io1_len == 5 && memcmp(io1, "ab:ok", 5) == 0);
    assert(out1_len == 6);

    /* status 1: inout buffer too small (return fits) */
    uint8_t io1b[2];
    memcpy(io1b, "cd", 2);
    size_t io1b_len = 2;
    uint8_t out1b[16];
    size_t out1b_len = 0;
    int32_t st1b = c_inout_opt(io1b, sizeof(io1b), &io1b_len, true, out1b, sizeof(out1b), &out1b_len);
    assert(st1b == 1);
    assert(io1b_len == 5);
    assert(out1b_len == 6 && memcmp(out1b, "你好", 6) == 0);

    /* status 2: inout fits + return is null (out_len untouched) */
    uint8_t io2[16];
    memcpy(io2, "xy", 2);
    size_t io2_len = 2;
    size_t out2_len = 0x1234;
    int32_t st2 = c_inout_opt(io2, sizeof(io2), &io2_len, false, NULL, 0, &out2_len);
    assert(st2 == 2);
    assert(io2_len == 5 && memcmp(io2, "xy:ok", 5) == 0);
    assert(out2_len == 0x1234);

    /* status 3: inout buffer too small + return is null (out_len untouched) */
    uint8_t io3[2];
    memcpy(io3, "zz", 2);
    size_t io3_len = 2;
    size_t out3_len = 0x5678;
    int32_t st3 = c_inout_opt(io3, sizeof(io3), &io3_len, false, NULL, 0, &out3_len);
    assert(st3 == 3);
    assert(io3_len == 5);
    assert(out3_len == 0x5678);

    printf("c11_v07_inout_opt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_nullable_string_shared_whitelist_and_inout_combo() {
    let dir = TempDir::create("shared");
    let ko = dir.path().join("optstr_sh.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_optstr_sh",
        "--out-dir",
        dist_str,
        "--export",
        "resolveOpt:c_resolve_opt",
        "--export",
        "inoutOpt:c_inout_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    #[cfg(target_os = "macos")]
    {
        let dylib = dist.join("libv07_optstr_sh.dylib");
        let nm = Command::new("nm")
            .args(["-gU"])
            .arg(&dylib)
            .output()
            .expect("run nm");
        assert!(nm.status.success(), "nm failed");
        let mut syms: Vec<&str> = std::str::from_utf8(&nm.stdout)
            .expect("utf8")
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .map(|s| s.strip_prefix('_').unwrap_or(s))
            .collect();
        syms.sort_unstable();
        assert_eq!(syms, vec!["c_inout_opt", "c_resolve_opt"]);
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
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
        .arg("-lv07_optstr_sh")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_inout_opt ok"
    );

    let neg = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_optstr_bad",
        "--out-dir",
        dist.join("bad").to_str().unwrap(),
        "--export",
        "badInoutStr:c_bad_inout_str",
    ]);
    assert_ne!(
        neg.status.code(),
        Some(0),
        "inout String -> String must be rejected"
    );
    let stderr = String::from_utf8_lossy(&neg.stderr);
    assert!(
        stderr.contains(
            "inout String parameters are not supported on non-nullable String-returning functions"
        ),
        "unexpected stderr:\n{stderr}"
    );
}
