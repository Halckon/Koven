//! End-to-end C++17 test + negative status abort probe for `String?` callbacks.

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
            "koven-c-lib-v07-cb-optstr-cpp-{prefix}-{}-{nanos}-{id}",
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
fun fetchOrNull(code: Int, f: (Int) -> String?): String? {
    return f(code)
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_cb_optstr_cpp.h"
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

int main(int argc, char **argv) {
    bool bad_status = (argc > 1 && std::strcmp(argv[1], "--bad") == 0);
    auto cb = [](int32_t code, uint8_t *out_ptr, size_t out_cap,
                 size_t *out_len, void *user_data) -> int32_t {
        bool force_bad = *static_cast<bool *>(user_data);
        if (force_bad) {
            return 3;
        }
        if (code == 0) {
            return 2;
        }
        const std::string s = "cpp_αβ";
        *out_len = s.size();
        if (out_cap < s.size()) {
            return 1;
        }
        std::memcpy(out_ptr, s.data(), s.size());
        return 0;
    };

    size_t len = 0;
    int32_t rc = c_fetch_or_null(0, cb, &bad_status, nullptr, 0, &len);
    if (rc != 2) {
        return 1;
    }

    std::vector<uint8_t> buf(2, 0);
    len = 0;
    rc = c_fetch_or_null(1, cb, &bad_status, buf.data(), buf.size(), &len);
    if (rc != 1 || len != 8) {
        return 2;
    }
    buf.resize(len);
    size_t len2 = 0;
    rc = c_fetch_or_null(1, cb, &bad_status, buf.data(), buf.size(), &len2);
    if (rc != 0 || len2 != 8) {
        return 3;
    }
    std::string out(reinterpret_cast<const char *>(buf.data()), len2);
    std::printf("%s:%zu\n", out.c_str(), len2);
    return 0;
}
"#;

#[test]
fn cli_v07_callback_nullable_string_cpp17_and_invalid_status_aborts() {
    let dir = TempDir::create("cpp");
    let ko = dir.path().join("cb_optstr_cpp.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_cb_optstr_cpp",
        "--out-dir",
        dist_str,
        "--export",
        "fetchOrNull:c_fetch_or_null",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let cpp = dir.path().join("host.cpp");
    fs::write(&cpp, CPP17_HOST).expect("write host.cpp");
    let exe = dir.path().join("host");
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
        .arg(&cpp)
        .arg(dist.join("libv07_cb_optstr_cpp.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C++17");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );

    let ok = Command::new(&exe).output().expect("run C++17 host");
    assert_eq!(
        ok.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "cpp_αβ:8");

    let bad = Command::new(&exe)
        .arg("--bad")
        .output()
        .expect("run bad status probe");
    assert!(
        !bad.status.success(),
        "expected abort on invalid callback status=3, got {:?}",
        bad.status
    );
}
