//! Idiomatic C++17 RAII host test for C ABI v0.5:
//! Wraps opaque handles in `std::unique_ptr<Koven_Resource, decltype(&Resource_free)>`,
//! adapts `inout String` to `std::string` with status-1 grow-and-retry,
//! and passes stateless lambdas as synchronous borrowed callbacks under
//! `-std=c++17 -Wall -Wextra -Werror -Wpedantic`.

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
            "koven-c-lib-v05-cpp-raii-{prefix}-{}-{nanos}-{id}",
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

const CPP_RAII_SRC: &str = r#"
class Resource(var score: Int)

fun openResource(score: Int): Resource = Resource(score)

fun transform(inout label: String, r: Resource, cb: (Int) -> Int): Int {
    label = label + ":processed"
    return cb(r.score)
}
"#;

const CPP17_RAII_HOST: &str = r#"
#include "v05_cpp_raii.h"
#include <cstdint>
#include <iostream>
#include <memory>
#include <string>

using ResourcePtr = std::unique_ptr<Koven_Resource, decltype(&Resource_free)>;

int main() {
    ResourcePtr res(c_open_resource(21), &Resource_free);
    if (!res) {
        return 1;
    }

    std::string label = "req";
    size_t len = label.size();
    int32_t factor = 2;
    auto cb = [](int32_t s, void *ud) -> int32_t {
        return s * (*static_cast<const int32_t *>(ud));
    };

    // Start with a deliberately tiny capacity to exercise the status==1 resize-and-retry idiom.
    label.resize(4);
    int32_t score = -1;
    int32_t rc = c_transform(
        reinterpret_cast<uint8_t *>(label.data()),
        label.size(),
        &len,
        res.get(),
        cb,
        &factor,
        &score);
    if (rc != 1 || score != 42 || len != 13) {
        return 2;
    }

    label.resize(len);
    size_t retry_len = 3; // original "req"
    score = -1;
    rc = c_transform(
        reinterpret_cast<uint8_t *>(label.data()),
        label.size(),
        &retry_len,
        res.get(),
        cb,
        &factor,
        &score);
    if (rc != 0 || score != 42 || retry_len != 13 || label != "req:processed") {
        return 3;
    }

    std::cout << "cpp17_v05_raii ok\n";
    return 0;
}
"#;

#[test]
fn cpp17_raii_unique_ptr_and_std_string_interop() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_cpp_raii.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CPP_RAII_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_cpp_raii",
            "--out-dir",
            dist_str,
            "--export",
            "openResource:c_open_resource",
            "--export",
            "transform:c_transform",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} cpp raii build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_RAII_HOST).expect("write host.cpp");

    let cpp_static = dir.path().join("cpp_static");
    let cxx_static = Command::new("c++")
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
        .arg(dist.join("libv05_cpp_raii.a"))
        .arg("-o")
        .arg(&cpp_static)
        .output()
        .expect("compile C++17 static");
    assert!(
        cxx_static.status.success(),
        "C++17 static failed:\n{}",
        String::from_utf8_lossy(&cxx_static.stderr)
    );
    let run_static = Command::new(&cpp_static)
        .output()
        .expect("run C++17 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "cpp17_v05_raii ok"
    );

    let cpp_shared = dir.path().join("cpp_shared");
    let cxx_shared = Command::new("c++")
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
        .arg("-lv05_cpp_raii")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared)
        .output()
        .expect("compile C++17 shared");
    assert!(
        cxx_shared.status.success(),
        "C++17 shared failed:\n{}",
        String::from_utf8_lossy(&cxx_shared.stderr)
    );
    let run_shared = Command::new(&cpp_shared)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "cpp17_v05_raii ok"
    );
}
