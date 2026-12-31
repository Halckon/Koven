//! End-to-end CLI tests for C ABI v0.4 `Char` fields inside `Copyable` POD `value class` structs:
//! - Direct `CharEntry`, nested `CharPair`, `inout CharEntry`, `CharEntry?`, and `List<CharEntry>`
//! - Verifies recursive Unicode scalar value validation (`<= 0x10FFFF`, excluding `0xD800..=0xDFFF`)
//! - Verifies C11 static/shared and C++17 shared host consumption plus `abort()` probes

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
            "koven-c-lib-v04-pod-char-{prefix}-{}-{nanos}-{id}",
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

const POD_CHAR_KOVEN_SRC: &str = r#"
value class CharEntry(val ch: Char, val weight: Int)
value class CharPair(val first: CharEntry, val second: CharEntry)

fun scoreEntry(entry: CharEntry): Int {
    if (entry.ch >= 'A' && entry.ch <= 'Z') {
        return entry.weight * 2
    }
    return entry.weight
}

fun bumpWeight(inout entry: CharEntry, delta: Int) {
    entry = CharEntry(entry.ch, entry.weight + delta)
}

fun scoreOptEntry(entry: CharEntry?): Int {
    return if (entry == null) -1 else scoreEntry(entry)
}

fun scorePair(pair: CharPair): Int {
    return scoreEntry(pair.first) + scoreEntry(pair.second)
}

fun scoreEntriesList(entries: List<CharEntry>): Int {
    var total = 0
    var i = 0
    while (i < entries.size) {
        total = total + scoreEntry(entries[i])
        i = i + 1
    }
    return total
}
"#;

const C11_POD_CHAR_HOST: &str = r#"
#include "v04_pod_char.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "const_surrogate") == 0) {
            CharEntry bad = { 0xD800u, 1 };
            (void)c_score_entry(&bad);
            return 0;
        }
        if (strcmp(argv[1], "inout_above_max") == 0) {
            CharEntry bad = { 0x110000u, 1 };
            c_bump_weight(&bad, 5);
            return 0;
        }
        if (strcmp(argv[1], "opt_surrogate") == 0) {
            CharEntry bad = { 0xDFFFu, 2 };
            (void)c_score_opt(&bad);
            return 0;
        }
        if (strcmp(argv[1], "nested_above_max") == 0) {
            CharPair bad = { { 'A', 1 }, { 0x110001u, 2 } };
            (void)c_score_pair(&bad);
            return 0;
        }
        if (strcmp(argv[1], "slice_surrogate") == 0) {
            CharEntry bad[2] = { { 'A', 3 }, { 0xD900u, 4 } };
            (void)c_score_list(bad, 2);
            return 0;
        }
    }

    CharEntry upper = { 'K', 10 };
    CharEntry emoji = { 0x1F600u, 7 };
    if (c_score_entry(&upper) != 20) return 1;
    if (c_score_entry(&emoji) != 7) return 2;

    c_bump_weight(&upper, 5);
    if (upper.ch != 'K' || upper.weight != 15) return 3;

    if (c_score_opt(NULL) != -1) return 4;
    if (c_score_opt(&upper) != 30) return 5;

    CharPair pair = { upper, emoji };
    if (c_score_pair(&pair) != 37) return 6;

    CharEntry list[2] = { upper, emoji };
    if (c_score_list(list, 2) != 37) return 7;
    if (c_score_list(NULL, 0) != 0) return 8;

    printf("c11_v04_pod_char ok\n");
    return 0;
}
"#;

const CPP17_POD_CHAR_HOST: &str = r#"
#include "v04_pod_char.h"
#include <array>
#include <iostream>

int main() {
    CharEntry a{ 'Z', 4 };
    CharEntry b{ 0x4E2Du, 6 };
    if (c_score_entry(&a) != 8) return 1;
    if (c_score_opt(nullptr) != -1) return 2;
    if (c_score_opt(&b) != 6) return 3;
    std::array<CharEntry, 2> items{ a, b };
    if (c_score_list(items.data(), items.size()) != 14) return 4;
    std::cout << "cpp17_v04_pod_char ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_pod_char_structs_and_validates_unicode() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_pod_char.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, POD_CHAR_KOVEN_SRC).expect("write v04_pod_char.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_pod_char",
            "--out-dir",
            dist_str,
            "--export",
            "scoreEntry:c_score_entry",
            "--export",
            "bumpWeight:c_bump_weight",
            "--export",
            "scoreOptEntry:c_score_opt",
            "--export",
            "scorePair:c_score_pair",
            "--export",
            "scoreEntriesList:c_score_list",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 pod char build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_POD_CHAR_HOST).expect("write host.c");

    let c_static_exe = dir.path().join("c_static");
    let cc_static = Command::new("cc")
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
        .arg(dist.join("libv04_pod_char.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_c_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_c_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v04_pod_char ok"
    );

    let expected_msg = "invalid Unicode scalar value passed to C ABI Char parameter";
    for mode in [
        "const_surrogate",
        "inout_above_max",
        "opt_surrogate",
        "nested_above_max",
        "slice_surrogate",
    ] {
        let abort_out = Command::new(&c_static_exe)
            .arg(mode)
            .output()
            .expect("run abort probe");
        assert!(!abort_out.status.success(), "expected abort for `{mode}`");
        assert!(
            String::from_utf8_lossy(&abort_out.stderr).contains(expected_msg),
            "unexpected stderr for `{mode}`: {}",
            String::from_utf8_lossy(&abort_out.stderr)
        );
    }

    let c_shared_exe = dir.path().join("c_shared");
    let cc_shared = Command::new("cc")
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
        .arg("-lv04_pod_char")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared host");
    assert!(cc_shared.status.success());
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v04_pod_char ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_POD_CHAR_HOST).expect("write host.cpp");
    let cpp_shared_exe = dir.path().join("cpp_shared");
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
        .arg("-lv04_pod_char")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared host");
    assert!(cxx_shared.status.success());
    let run_cpp = Command::new(&cpp_shared_exe)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v04_pod_char ok"
    );
}
