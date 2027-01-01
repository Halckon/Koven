//! End-to-end C++17 test for nullable opaque handle (`T?`) with `std::unique_ptr` RAII
//! and `std::string` retry over the `0/1/2/3` bitmask status contract.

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
            "koven-c-lib-v07-opt-handle-cpp17-{prefix}-{}-{nanos}-{id}",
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
class Token(var score: Int)

fun makeToken(inout tag: String, score: Int): Token? {
    if (score <= 0) {
        tag = tag + ":empty"
        return null
    }
    tag = tag + ":ok"
    return Token(score)
}

fun tokenScore(t: Token?): Int {
    if (t != null) {
        return t.score
    }
    return -1
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_opt_handle_cpp.h"
#include <cassert>
#include <cstdint>
#include <iostream>
#include <memory>
#include <string>

#include <vector>

struct TokenDeleter {
    void operator()(Koven_Token *p) const noexcept { Token_free(p); }
};
using TokenPtr = std::unique_ptr<Koven_Token, TokenDeleter>;

static TokenPtr call_with_retry(std::string &tag, int32_t score, bool &was_null) {
    std::vector<uint8_t> buf(tag.begin(), tag.end());
    buf.resize(std::max<size_t>(buf.size(), 2));
    size_t len = tag.size();
    Koven_Token *raw = nullptr;
    int32_t st = c_make_token(buf.data(), buf.size(), &len, score, &raw);
    if ((st & 1) != 0) {
        TokenPtr keep(raw);
        buf.assign(tag.begin(), tag.end());
        buf.resize(len);
        len = tag.size();
        raw = nullptr;
        st = c_make_token(buf.data(), buf.size(), &len, score, &raw);
        assert((st & 1) == 0);
    }
    tag.assign(reinterpret_cast<const char *>(buf.data()), len);
    was_null = (st & 2) != 0;
    return TokenPtr(was_null ? nullptr : raw);
}

int main() {
    std::string tag = "t";
    bool is_null = true;
    TokenPtr t1 = call_with_retry(tag, 42, is_null);
    assert(!is_null && t1 != nullptr);
    assert(tag == "t:ok");
    assert(c_token_score(t1.get()) == 42);

    std::string tag2 = "z";
    TokenPtr t2 = call_with_retry(tag2, 0, is_null);
    assert(is_null && t2 == nullptr);
    assert(tag2 == "z:empty");
    assert(c_token_score(nullptr) == -1);

    std::cout << "cpp17_v07_opt_handle ok\n";
    return 0;
}
"#;

#[test]
fn cli_v07_nullable_opaque_handle_cpp17_raii() {
    let dir = TempDir::create("raii");
    let ko = dir.path().join("v07_opt_handle_cpp.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_opt_handle_cpp",
        "--out-dir",
        dist_str,
        "--export",
        "makeToken:c_make_token",
        "--export",
        "tokenScore:c_token_score",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe = dir.path().join("host_cpp");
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
        .arg("-lv07_opt_handle_cpp")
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
        "cpp17_v07_opt_handle ok"
    );
}
