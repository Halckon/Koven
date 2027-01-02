//! Combined v0.8 header, pkg-config `.pc`, `nm -gU` whitelist, C11, and C++17
//! strict-warning (`-Wall -Wextra -Werror -Wpedantic`) integration test covering
//! all v0.8 nullable views together in one shared library.

use std::{
    collections::BTreeSet,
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
            "koven-c-lib-v08-comb-{prefix}-{}-{nanos}-{id}",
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

fn exported_global_symbols(path: &Path) -> BTreeSet<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(path)
            .output()
            .expect("run nm -gU")
    } else {
        Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(path)
            .output()
            .expect("run nm -g --defined-only")
    };
    assert!(
        output.status.success(),
        "nm failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut symbols = BTreeSet::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (sym_type, name) = match (parts.next(), parts.next()) {
            (Some(ty), Some(sym)) => (ty, sym),
            (Some(sym), None) => (first, sym),
            _ => continue,
        };
        if sym_type == "T" {
            let normalized = if cfg!(target_os = "macos") {
                name.strip_prefix('_').unwrap_or(name)
            } else {
                name.split("@@").next().unwrap_or(name)
            };
            symbols.insert(normalized.to_owned());
        }
    }
    symbols
}

const SOURCE_KO: &str = r#"
value class Vec2(val x: Double, val y: Double)

class Session(val count: Int)

fun makeSession(
    tag: String?,
    nums: List<Int>?,
    vecs: List<Vec2>?,
    cb: (String?, List<Int>?, List<Vec2>?) -> Int
): Session {
    return Session(cb(tag, nums, vecs))
}

fun sessionCount(s: Session?): Int {
    if (s != null) {
        return s.count
    }
    return -1
}
"#;

const C11_HOST: &str = r#"
#include "v08_combined.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

static int32_t comb_cb(
    const uint8_t *s_ptr, size_t s_len, bool s_present,
    const int32_t *n_ptr, size_t n_len, bool n_present,
    const Vec2 *v_ptr, size_t v_len, bool v_present,
    void *user_data
) {
    (void)s_ptr; (void)n_ptr; (void)v_ptr;
    int32_t acc = *(const int32_t *)user_data;
    if (s_present) acc += (int32_t)s_len;
    if (n_present) acc += (int32_t)n_len;
    if (v_present) acc += (int32_t)v_len;
    return acc;
}

int main(void) {
    int32_t base = 100;
    const uint8_t tag[] = "hi";
    int32_t nums[] = { 1, 2, 3 };
    Vec2 vecs[] = { { 1.0, 2.0 }, { 3.0, 4.0 } };

    Koven_Session *s = c_make_session(tag, 2, true, nums, 3, true, vecs, 2, true, comb_cb, &base);
    assert(s != NULL);
    assert(c_session_count(s) == 107);
    assert(c_session_count(NULL) == -1);
    Session_free(s);

    Koven_Session *s2 = c_make_session(NULL, 0, false, NULL, 0, false, NULL, 0, false, comb_cb, &base);
    assert(s2 != NULL && c_session_count(s2) == 100);
    Session_free(s2);

    printf("c11_v08_combined ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v08_combined.h"
#include <cassert>
#include <iostream>
#include <memory>
#include <optional>
#include <string_view>
#include <vector>

struct SessionDeleter {
    void operator()(Koven_Session *p) const noexcept { Session_free(p); }
};

static int32_t cpp_cb(
    const uint8_t *s_ptr, size_t s_len, bool s_present,
    const int32_t *n_ptr, size_t n_len, bool n_present,
    const Vec2 *v_ptr, size_t v_len, bool v_present,
    void *user_data
) {
    (void)v_ptr;
    int32_t acc = *static_cast<const int32_t *>(user_data);
    std::optional<std::string_view> sv;
    if (s_present) sv = std::string_view(reinterpret_cast<const char *>(s_ptr), s_len);
    if (sv) acc += static_cast<int32_t>(sv->size());
    if (n_present) {
        std::vector<int32_t> ns(n_ptr, n_ptr + n_len);
        for (int32_t x : ns) acc += x;
    }
    if (v_present) acc += static_cast<int32_t>(v_len * 10);
    return acc;
}

int main() {
    int32_t base = 0;
    std::string_view tag = "abc";
    std::vector<int32_t> nums = { 4, 5 };
    std::vector<Vec2> vecs = { { 0.0, 1.0 } };

    std::unique_ptr<Koven_Session, SessionDeleter> s(c_make_session(
        reinterpret_cast<const uint8_t *>(tag.data()), tag.size(), true,
        nums.data(), nums.size(), true,
        vecs.data(), vecs.size(), true,
        cpp_cb, &base
    ));
    assert(s != nullptr && c_session_count(s.get()) == 22);
    assert(c_session_count(nullptr) == -1);
    std::cout << "cpp17_v08_combined ok\n";
    return 0;
}
"#;

#[test]
fn cli_v08_combined_header_pkgconfig_c11_and_cpp17() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v08_combined.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_combined",
        "--emit-pkg-config",
        "--out-dir",
        dist_str,
        "--export",
        "makeSession:c_make_session",
        "--export",
        "sessionCount:c_session_count",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let pc = fs::read_to_string(dist.join("v08_combined.pc")).expect("read .pc");
    assert!(pc.contains("-lv08_combined"), "{pc}");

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
        .arg("-lv08_combined")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v08_combined ok"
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
        .arg("-lv08_combined")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v08_combined ok"
    );

    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libv08_combined.dylib"
    } else {
        "libv08_combined.so"
    });
    let expected_symbols: BTreeSet<String> = ["c_make_session", "c_session_count", "Session_free"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        exported_global_symbols(&shared_path),
        expected_symbols,
        "shared library exported unexpected symbols"
    );
}
