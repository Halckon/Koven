//! End-to-end C ABI v0.7 test verifying that a POD value class literally named
//! `out_val` returned via a synchronous callback does not get shadowed by the
//! callback parameter name in either C11 or C++17 headers.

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
            "koven-c-lib-v07-cbshadow-{prefix}-{}-{nanos}-{id}",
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
value class out_val(val x: Int, val y: Int)

fun evalPair(seed: Int, cb: (Int) -> out_val): Int {
    val p = cb(seed)
    return p.x + p.y
}
"#;

const C11_HOST: &str = r#"
#include "v07_cb_shadow.h"
#include <stdio.h>

static void make_pair(int32_t seed, out_val *dst, void *ud) {
    (void)ud;
    dst->x = seed + 1;
    dst->y = seed * 2;
}

int main(void) {
    printf("%d\n", c_eval_pair(10, make_pair, NULL));
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_cb_shadow.h"
#include <cstdio>

static void make_pair(int32_t seed, out_val *dst, void *) {
    dst->x = seed + 2;
    dst->y = seed * 3;
}

int main() {
    std::printf("%d\n", c_eval_pair(10, make_pair, nullptr));
    return 0;
}
"#;

#[test]
fn cli_v07_callback_pod_named_out_val_compiles_in_c11_and_cpp17() {
    let dir = TempDir::create("outval");
    let ko = dir.path().join("cb_shadow.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_cb_shadow",
        "--out-dir",
        dist_str,
        "--export",
        "evalPair:c_eval_pair",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let hdr = fs::read_to_string(dist.join("v07_cb_shadow.h")).expect("read header");
    assert!(
        hdr.contains("out_val *out_val_p"),
        "expected disambiguated callback out parameter `out_val *out_val_p`:\n{hdr}"
    );

    let c_src = dir.path().join("host.c");
    fs::write(&c_src, C11_HOST).expect("write host.c");
    let c_bin = dir.path().join("host_c");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&c_src)
        .arg(dist.join("libv07_cb_shadow.a"))
        .arg("-o")
        .arg(&c_bin)
        .output()
        .expect("compile C11");
    assert!(
        cc.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let c_run = Command::new(&c_bin).output().expect("run C11");
    assert_eq!(c_run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&c_run.stdout).trim(), "31");

    let cpp_src = dir.path().join("host.cpp");
    fs::write(&cpp_src, CPP17_HOST).expect("write host.cpp");
    let cpp_bin = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&cpp_src)
        .arg(dist.join("libv07_cb_shadow.a"))
        .arg("-o")
        .arg(&cpp_bin)
        .output()
        .expect("compile C++17");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let cpp_run = Command::new(&cpp_bin).output().expect("run C++17");
    assert_eq!(cpp_run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&cpp_run.stdout).trim(), "42");
}
