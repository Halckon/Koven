//! End-to-end C ABI v0.7 header hygiene tests:
//! - Double `#include` idempotency under strict C11 (`-Wpedantic`) and C++17 (`-Werror`)
//! - Custom `-DKOVEN_API=...` override without macro redefinition warnings
//! - `foo-bar.h` and `foo_bar.h` coexisting in a single C++17 translation unit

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
            "koven-c-lib-v07-hdr-{prefix}-{}-{nanos}-{id}",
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

#[test]
fn cli_v07_header_supports_double_include_and_koven_api_override_in_c11_and_cpp17() {
    let dir = TempDir::create("override");
    let ko_a = dir.path().join("a.ko");
    let ko_b = dir.path().join("b.ko");
    fs::write(&ko_a, "fun leftFn(x: Int): Int { return x + 1 }\n").expect("write a.ko");
    fs::write(&ko_b, "fun rightFn(x: Int): Int { return x + 2 }\n").expect("write b.ko");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    for (ko, name, export) in [
        (&ko_a, "foo-bar", "leftFn:c_left_fn"),
        (&ko_b, "foo_bar", "rightFn:c_right_fn"),
    ] {
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            name,
            "--out-dir",
            dist_str,
            "--export",
            export,
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "build failed for {name}:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        r#"
#include "foo-bar.h"
#include "foo-bar.h"
#include "foo_bar.h"
#include "foo_bar.h"
#include <stdio.h>
int main(void) {
    if (c_left_fn(10) != 11) return 1;
    if (c_right_fn(10) != 12) return 2;
    printf("v07_c11_hdr ok\n");
    return 0;
}
"#,
    )
    .expect("write host.c");

    let exe_c = dir.path().join("host_c");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-DKOVEN_API=__attribute__((visibility(\"default\")))",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg(dist.join("libfoo-bar.a"))
        .arg(dist.join("libfoo_bar.a"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "v07_c11_hdr ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(
        &host_cpp,
        r#"
#include "foo-bar.h"
#include "foo-bar.h"
#include "foo_bar.h"
#include "foo_bar.h"
#include <cstdio>
int main() {
    if (c_left_fn(20) != 21) return 1;
    if (c_right_fn(20) != 22) return 2;
    std::printf("v07_cpp17_hdr ok\n");
    return 0;
}
"#,
    )
    .expect("write host.cpp");

    let exe_cpp = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DKOVEN_API=__attribute__((visibility(\"default\")))",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg(dist.join("libfoo-bar.a"))
        .arg(dist.join("libfoo_bar.a"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "v07_cpp17_hdr ok"
    );
}
