//! End-to-end v0.8 test for synchronous borrowed callbacks accepting `String?`
//! (`const uint8_t *, size_t, bool`) from both C11 and C++17 (`std::optional<std::string_view>`).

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
            "koven-c-lib-v08-cb-opt-str-{prefix}-{}-{nanos}-{id}",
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
fun inspectOptStr(s: String?, cb: (String?) -> Int): Int {
    return cb(s)
}
"#;

const C11_HOST: &str = r#"
#include "v08_cb_opt_str.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

static int32_t measure_cb(const uint8_t *ptr, size_t len, bool present, void *user_data) {
    int32_t fallback = *(const int32_t *)user_data;
    if (!present) {
        return fallback;
    }
    assert(ptr != NULL || len == 0);
    return (int32_t)len;
}

int main(void) {
    int32_t fallback = -42;
    assert(c_inspect_opt_str(NULL, 0, false, measure_cb, &fallback) == -42);
    assert(c_inspect_opt_str(NULL, 0, true, measure_cb, &fallback) == 0);
    const uint8_t msg[] = "你好!";
    assert(c_inspect_opt_str(msg, 7, true, measure_cb, &fallback) == 7);
    printf("c11_v08_cb_opt_str ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v08_cb_opt_str.h"
#include <cassert>
#include <cstdint>
#include <iostream>
#include <optional>
#include <string_view>

static int32_t cpp_measure(const uint8_t *ptr, size_t len, bool present, void *user_data) {
    auto fallback = *static_cast<const int32_t *>(user_data);
    std::optional<std::string_view> view;
    if (present) {
        view = std::string_view(reinterpret_cast<const char *>(ptr), len);
    }
    return view.has_value() ? static_cast<int32_t>(view->size()) : fallback;
}

int main() {
    int32_t fallback = -11;
    assert(c_inspect_opt_str(nullptr, 0, false, cpp_measure, &fallback) == -11);
    assert(c_inspect_opt_str(nullptr, 0, true, cpp_measure, &fallback) == 0);
    std::string_view s = "koven";
    assert(c_inspect_opt_str(reinterpret_cast<const uint8_t *>(s.data()), s.size(), true, cpp_measure, &fallback) == 5);
    std::cout << "cpp17_v08_cb_opt_str ok\n";
    return 0;
}
"#;

#[test]
fn cli_v08_callback_nullable_string_view_c11_and_cpp17() {
    let dir = TempDir::create("both");
    let ko = dir.path().join("v08_cb_opt_str.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_cb_opt_str",
        "--out-dir",
        dist_str,
        "--export",
        "inspectOptStr:c_inspect_opt_str",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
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
        .arg("-lv08_cb_opt_str")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v08_cb_opt_str ok"
    );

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
        .arg("-lv08_cb_opt_str")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 link failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v08_cb_opt_str ok"
    );
}
