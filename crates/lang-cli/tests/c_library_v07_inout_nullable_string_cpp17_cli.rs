//! End-to-end C++17 test for v0.7 `inout String` combined with `String?` return
//! (`0=ok`, `1=buffer_too_small`, `2=null`, `3=buffer_too_small+null`) with `std::string` retry,
//! empty-string `NULL+0`, and multi-byte UTF-8 round-trips.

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
            "koven-c-lib-v07-inout-opt-cpp17-{prefix}-{}-{nanos}-{id}",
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
fun transformOpt(inout s: String, mode: Int): String? {
    if (mode == 0) {
        s = s + "!"
        return "✓ok"
    }
    if (mode == 1) {
        s = s + "-长后缀"
        return null
    }
    if (mode == 2) {
        s = ""
        return ""
    }
    s = s + ":end"
    return "你好世界"
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_inout_opt_cpp17.h"
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <optional>
#include <string>

static std::optional<std::string> call_transform(std::string &io, int32_t mode) {
    std::string io_buf = io;
    std::string out_buf(2, '\0');
    size_t io_len = io_buf.size();
    size_t out_len = 0xdeadbeef;
    int32_t st = c_transform_opt(
        reinterpret_cast<uint8_t *>(io_buf.data()),
        io_buf.size(),
        &io_len,
        mode,
        reinterpret_cast<uint8_t *>(out_buf.data()),
        out_buf.size(),
        &out_len
    );
    if (st == 0) {
        io.assign(io_buf.data(), io_len);
        return std::string(out_buf.data(), out_len);
    }
    if (st == 2) {
        assert(out_len == 0xdeadbeef);
        io.assign(io_buf.data(), io_len);
        return std::nullopt;
    }
    bool is_null = (st & 2) != 0;
    size_t needed_io = io_len;
    size_t needed_out = is_null ? 0 : out_len;
    if (is_null) {
        assert(out_len == 0xdeadbeef);
    }
    std::string io_retry = io;
    io_retry.resize(needed_io > io.size() ? needed_io : io.size());
    size_t retry_io_len = io.size();
    std::string out_retry(needed_out, '\0');
    size_t retry_out_len = 0xbeef;
    int32_t st2 = c_transform_opt(
        reinterpret_cast<uint8_t *>(io_retry.data()),
        io_retry.size(),
        &retry_io_len,
        mode,
        is_null ? nullptr : reinterpret_cast<uint8_t *>(out_retry.data()),
        out_retry.size(),
        &retry_out_len
    );
    assert(st2 == (is_null ? 2 : 0));
    io.assign(io_retry.data(), retry_io_len);
    if (is_null) {
        assert(retry_out_len == 0xbeef);
        return std::nullopt;
    }
    return std::string(out_retry.data(), retry_out_len);
}

int main() {
    std::string s0 = "a";
    auto r0 = call_transform(s0, 0);
    assert(s0 == "a!");
    assert(r0.has_value() && *r0 == "✓ok");

    std::string s1 = "x";
    auto r1 = call_transform(s1, 1);
    assert(s1 == "x-长后缀");
    assert(!r1.has_value());

    std::string s2 = "clear";
    auto r2 = call_transform(s2, 2);
    assert(s2.empty());
    assert(r2.has_value() && r2->empty());

    std::string s3 = "k";
    auto r3 = call_transform(s3, 3);
    assert(s3 == "k:end");
    assert(r3.has_value() && *r3 == "你好世界");

    // Empty inout String with NULL+0 and null return -> status 3 when inout grows
    size_t empty_len = 0;
    size_t sentinel_out_len = 0x42;
    int32_t st_empty_null = c_transform_opt(nullptr, 0, &empty_len, 1, nullptr, 0, &sentinel_out_len);
    assert(st_empty_null == 3);
    assert(empty_len == std::strlen("-长后缀"));
    assert(sentinel_out_len == 0x42);

    std::cout << "cpp17_v07_inout_opt ok\n";
    return 0;
}
"#;

#[test]
fn cli_v07_inout_nullable_string_cpp17() {
    let dir = TempDir::create("cpp17");
    let ko = dir.path().join("v07_inout_opt_cpp17.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_inout_opt_cpp17",
        "--out-dir",
        dist_str,
        "--export",
        "transformOpt:c_transform_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe = dir.path().join("host_cpp17");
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
        .arg("-lv07_inout_opt_cpp17")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 link failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );

    let run = Command::new(&exe).output().expect("run C++17 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C++17 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "cpp17_v07_inout_opt ok"
    );
}
