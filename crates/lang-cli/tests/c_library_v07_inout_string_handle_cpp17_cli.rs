//! End-to-end C++17 v0.7 test combining caller-buffered `inout String`
//! (`buffer_too_small` retry) with owned opaque handle return and `std::unique_ptr` RAII.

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
            "koven-c-lib-v07-iostr-cpp-{prefix}-{}-{nanos}-{id}",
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
class Tag(val len: Int)

fun appendAndTag(inout s: String, suffix: String): Tag {
    s = s + suffix
    return Tag(s.length)
}

fun tagLen(t: Tag): Int {
    return t.len
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_iostr_cpp.h"
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

struct TagDeleter {
    void operator()(Koven_Tag *p) const noexcept { Tag_free(p); }
};

int main() {
    std::string init = "hi";
    std::vector<uint8_t> buf(4, 0);
    std::memcpy(buf.data(), init.data(), init.size());
    size_t len = init.size();

    Koven_Tag *raw = nullptr;
    int32_t rc = c_append_and_tag(buf.data(), buf.size(), &len,
                                  reinterpret_cast<const uint8_t *>("_koven"), 6, &raw);
    if (rc != 1 || len != 8 || raw == nullptr) {
        std::fprintf(stderr, "expected buffer_too_small with handle: rc=%d len=%zu raw=%p\n",
                     rc, len, static_cast<void *>(raw));
        return 1;
    }
    Tag_free(raw);
    raw = nullptr;

    buf.resize(len);
    len = init.size();
    std::memcpy(buf.data(), init.data(), init.size());
    rc = c_append_and_tag(buf.data(), buf.size(), &len,
                          reinterpret_cast<const uint8_t *>("_koven"), 6, &raw);
    if (rc != 0 || len != 8 || raw == nullptr) {
        std::fprintf(stderr, "expected ok: rc=%d len=%zu\n", rc, len);
        return 2;
    }

    std::unique_ptr<Koven_Tag, TagDeleter> guard(raw);
    std::string out(reinterpret_cast<const char *>(buf.data()), len);
    if (out != "hi_koven" || c_tag_len(guard.get()) != 8) {
        std::fprintf(stderr, "unexpected: out=%s tag=%d\n", out.c_str(), c_tag_len(guard.get()));
        return 3;
    }
    std::printf("%s:%d\n", out.c_str(), c_tag_len(guard.get()));
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_handle_return_cpp17_raii_retry() {
    let dir = TempDir::create("raii");
    let ko = dir.path().join("iostr.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_iostr_cpp",
        "--out-dir",
        dist_str,
        "--export",
        "appendAndTag:c_append_and_tag",
        "--export",
        "tagLen:c_tag_len",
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
        .arg(dist.join("libv07_iostr_cpp.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C++17");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );

    let run = Command::new(&exe).output().expect("run C++17 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "hi_koven:8");
}
