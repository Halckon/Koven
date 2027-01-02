//! End-to-end CLI tests for C ABI v1.0 `inout h: T?` (nullable opaque handle inout):
//! - Maps `inout h: T?` -> `Koven_T **argN` (`argN` non-null, `*argN` may be `NULL`)
//! - Verifies `NULL -> NULL`, `NULL -> live`, `live -> live (mutated)`,
//!   `live -> new live (replacement)`, `live -> NULL`, and explicit `Counter_free`
//! - Uses observable `deinit()` prints (`drop:<id>`) to prove each replaced, cleared,
//!   and freed handle is destroyed **exactly once** in exact order
//! - Verifies runtime abort on outer `argN == NULL` (`null inout handle pointer passed to C ABI parameter`)
//! - Verifies exact shared-library dynamic exported symbol whitelist via `support/c_library.rs`
//! - Compiles and runs under strict C11 and C++17 (`-Wall -Wextra -Werror -Wpedantic`).

#[path = "support/c_library.rs"]
mod c_library_support;

use c_library_support::{assert_aborted_with, exported_dynamic_symbols};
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
            "koven-c-lib-v10-inout-opt-handle-{prefix}-{}-{nanos}-{id}",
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
class Counter(val id: Int, var count: Int) {
    deinit() {
        println("drop:${this.id}")
    }
}

fun makeCounter(id: Int, init: Int): Counter {
    return Counter(id, init)
}

fun readCounter(c: Counter?): Int {
    if (c == null) {
        return -1
    }
    return c.count
}

fun ensureAndBump(inout c: Counter?, id: Int, delta: Int, clear: Boolean): Int {
    if (clear) {
        c = null
        return -1
    }
    if (c == null) {
        c = Counter(id, delta)
        return delta
    }
    c.count = c.count + delta
    return c.count
}

fun replaceCounter(inout c: Counter?, newId: Int, init: Int): Int {
    c = Counter(newId, init)
    return init
}
"#;

const C11_HOST: &str = r#"
#include "v10_inout_opt_handle.h"
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "null_pp") == 0) {
        (void)c_ensure_and_bump(NULL, 0, 1, false);
        return 0;
    }

    Koven_Counter *h = NULL;
    // NULL -> NULL (clear=true): no drop
    if (c_ensure_and_bump(&h, 0, 10, true) != -1 || h != NULL) return 1;
    if (c_read_counter(h) != -1) return 2;

    // NULL -> live handle id=1: no drop
    if (c_ensure_and_bump(&h, 1, 10, false) != 10 || h == NULL) return 3;
    if (c_read_counter(h) != 10) return 4;

    // live(id=1) -> live(id=1) (mutated in place): no drop
    if (c_ensure_and_bump(&h, 1, 5, false) != 15 || h == NULL) return 5;
    if (c_read_counter(h) != 15) return 6;

    // live(id=1) -> new live(id=2) replacement: must drop id=1 once
    if (c_replace_counter(&h, 2, 42) != 42 || h == NULL) return 7;
    if (c_read_counter(h) != 42) return 8;

    // live(id=2) -> NULL: must drop id=2 once
    if (c_ensure_and_bump(&h, 0, 0, true) != -1 || h != NULL) return 9;
    if (c_read_counter(h) != -1) return 10;

    // Owned handle id=3 created directly, mutated via inout, then freed by C: must drop id=3 once
    Koven_Counter *owned = c_make_counter(3, 100);
    if (owned == NULL) return 11;
    if (c_ensure_and_bump(&owned, 3, 23, false) != 123 || owned == NULL) return 12;
    if (c_read_counter(owned) != 123) return 13;
    Counter_free(owned);
    Counter_free(NULL);

    printf("c11_v10_inout_opt_handle ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v10_inout_opt_handle.h"
#include <iostream>

int main() {
    Koven_Counter *h = nullptr;
    if (c_ensure_and_bump(&h, 10, 7, false) != 7 || h == nullptr) return 1;
    if (c_ensure_and_bump(&h, 10, 3, false) != 10 || h == nullptr) return 2;
    if (c_replace_counter(&h, 11, 50) != 50 || h == nullptr) return 3;
    if (c_ensure_and_bump(&h, 0, 0, true) != -1 || h != nullptr) return 4;
    std::cout << "cpp17_v10_inout_opt_handle ok\n";
    return 0;
}
"#;

#[test]
fn cli_v10_inout_nullable_opaque_handle() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("inout_opt_handle.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            kind,
            "--lib-name",
            "v10_inout_opt_handle",
            "--out-dir",
            dist_str,
            "--export",
            "makeCounter:c_make_counter",
            "--export",
            "readCounter:c_read_counter",
            "--export",
            "ensureAndBump:c_ensure_and_bump",
            "--export",
            "replaceCounter:c_replace_counter",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v10_inout_opt_handle.h")).expect("read header");
    for expected in [
        "#include <stdbool.h>",
        "KOVEN_API int32_t c_ensure_and_bump(Koven_Counter **arg0, int32_t arg1, int32_t arg2, bool arg3);",
        "KOVEN_API int32_t c_replace_counter(Koven_Counter **arg0, int32_t arg1, int32_t arg2);",
        "arg0 non-null inout nullable Koven_Counter** (*arg may be NULL)",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in header:\n{header}"
        );
    }

    let shared_ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let shared_lib = dist.join(format!("libv10_inout_opt_handle.{shared_ext}"));
    let syms = exported_dynamic_symbols(&shared_lib);
    let expected_syms: BTreeSet<String> = [
        "Counter_free",
        "c_ensure_and_bump",
        "c_make_counter",
        "c_read_counter",
        "c_replace_counter",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(syms, expected_syms, "unexpected dynamic exports: {syms:?}");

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
        .arg(dist.join("libv10_inout_opt_handle.a"))
        .arg("-o")
        .arg(&exe_c)
        .output()
        .expect("compile C11 static");
    assert!(
        cc.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(
        run_c.status.code(),
        Some(0),
        "C11 host failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_c.stdout),
        String::from_utf8_lossy(&run_c.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "drop:1\ndrop:2\ndrop:3\nc11_v10_inout_opt_handle ok"
    );

    let abort_out = Command::new(&exe_c)
        .arg("null_pp")
        .output()
        .expect("run null_pp probe");
    assert_aborted_with(
        &abort_out,
        "null_pp",
        "null inout handle pointer passed to C ABI parameter",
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
        .arg("-lv10_inout_opt_handle")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe_cpp)
        .output()
        .expect("compile C++17 shared");
    assert!(
        cxx.status.success(),
        "C++17 compile failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "drop:10\ndrop:11\ncpp17_v10_inout_opt_handle ok"
    );
}
