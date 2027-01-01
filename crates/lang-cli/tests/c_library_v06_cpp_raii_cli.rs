//! End-to-end C++17 RAII CLI test for C ABI v0.6:
//! - Wraps `OpaqueHandle` in `std::unique_ptr<Koven_Doc, decltype(&Doc_free)>`
//! - Retries `inout String` + `OpaqueHandle` return on `status == 1` using `std::string`
//! - Uses stateless C++17 lambdas for `StringView` + `NullablePodStruct` -> 2-stage `String`
//!   callback round-trips (including multibyte UTF-8 `"你好🚀"`)
//! - Compiled under `c++ -std=c++17 -Wall -Wextra -Werror`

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
            "koven-c-lib-v06-cpp-raii-{prefix}-{}-{nanos}-{id}",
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
value class Tag(val code: Int)

class Doc(val score: Int)

fun docScore(d: Doc): Int {
    return d.score
}

fun updateDoc(
    inout text: String,
    tag: Tag?,
    cb: (String, Tag?) -> String
): Doc {
    val next = cb(text, tag)
    val len = next.length
    val bonus = if (tag == null) { 0 } else { tag.code }
    text = next
    return Doc(len + bonus)
}
"#;

const CPP17_HOST: &str = r#"
#include "v06_cpp_raii.h"
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>

int main() {
    auto format_cb = [](
        const uint8_t *ptr,
        size_t len,
        const Tag *tag,
        uint8_t *out_ptr,
        size_t out_cap,
        size_t *out_len,
        void *ud
    ) -> int32_t {
        (void)ud;
        std::string s(reinterpret_cast<const char *>(ptr), len);
        if (tag != nullptr) {
            s += ":你好🚀";
        } else {
            s += ":none";
        }
        *out_len = s.size();
        if (out_cap < s.size()) {
            return 1;
        }
        std::memcpy(out_ptr, s.data(), s.size());
        return 0;
    };

    // Case 1: intentionally undersized buffer triggers status == 1 while still returning a valid Doc.
    {
        std::string buf = "hi";
        size_t len = buf.size();
        Koven_Doc *raw = nullptr;
        Tag t{ 7 };
        int32_t st = c_update_doc(
            reinterpret_cast<uint8_t *>(&buf[0]),
            buf.size(),
            &len,
            &t,
            format_cb,
            nullptr,
            &raw
        );
        std::unique_ptr<Koven_Doc, decltype(&Doc_free)> doc(raw, &Doc_free);
        if (st != 1 || !doc) return 1;
        // "hi" (2) + ":你好🚀" (1 + 3 + 3 + 4 = 11) = 13 bytes
        if (len != 13) return 2;
        if (c_doc_score(doc.get()) != 13 + 7) return 3;

        // Retry with resized std::string.
        buf.resize(len);
        size_t retry_len = 2;
        Koven_Doc *raw2 = nullptr;
        st = c_update_doc(
            reinterpret_cast<uint8_t *>(&buf[0]),
            buf.size(),
            &retry_len,
            &t,
            format_cb,
            nullptr,
            &raw2
        );
        std::unique_ptr<Koven_Doc, decltype(&Doc_free)> doc2(raw2, &Doc_free);
        if (st != 0 || !doc2 || retry_len != 13) return 4;
        if (buf != "hi:你好🚀") return 5;
        if (c_doc_score(doc2.get()) != 20) return 6;
    }

    // Case 2: NULL Tag? callback param.
    {
        std::string buf(32, '\0');
        std::memcpy(&buf[0], "ok", 2);
        size_t len = 2;
        Koven_Doc *raw = nullptr;
        int32_t st = c_update_doc(
            reinterpret_cast<uint8_t *>(&buf[0]),
            buf.size(),
            &len,
            nullptr,
            format_cb,
            nullptr,
            &raw
        );
        std::unique_ptr<Koven_Doc, decltype(&Doc_free)> doc(raw, &Doc_free);
        if (st != 0 || !doc || len != 7) return 7;
        buf.resize(len);
        if (buf != "ok:none") return 8;
        if (c_doc_score(doc.get()) != 7) return 9;
    }

    std::printf("v06_cpp_raii ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_cpp17_raii_with_inout_string_handle_and_utf8_callback() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cpp_raii.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cpp_raii",
        "--out-dir",
        dist_str,
        "--export",
        "docScore:c_doc_score",
        "--export",
        "updateDoc:c_update_doc",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe = dir.path().join("host");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg(dist.join("libv06_cpp_raii.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 link failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );

    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_cpp_raii ok"
    );
}
