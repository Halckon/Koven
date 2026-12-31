//! End-to-end CLI tests for C ABI v0.4 `Boolean` fields inside `Copyable` POD `value class` structs:
//! - Direct `FlagEntry`, nested `FlagPair`, `inout FlagEntry`, `FlagEntry?` param/return
//! - Verifies dirty non-0/1 C byte (`0x2Au`) normalization to `true` on entry and `0/1` writeback
//! - Verifies `<stdbool.h>` emission, layout static assertions, and C11/C++17 host consumption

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
            "koven-c-lib-v04-pod-bool-{prefix}-{}-{nanos}-{id}",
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

const POD_BOOL_KOVEN_SRC: &str = r#"
value class FlagEntry(val enabled: Boolean, val code: Int)
value class FlagPair(val primary: FlagEntry, val secondary: FlagEntry)

fun scoreFlag(entry: FlagEntry): Int {
    return if (entry.enabled) entry.code * 10 else entry.code
}

fun toggleFlag(inout entry: FlagEntry, delta: Int) {
    entry = FlagEntry(!entry.enabled, entry.code + delta)
}

fun pickEnabled(opt: FlagEntry?): FlagEntry? {
    if (opt == null) {
        return null
    }
    if (opt.enabled) {
        return FlagEntry(true, opt.code + 1)
    }
    return null
}

fun scorePair(pair: FlagPair): Int {
    return scoreFlag(pair.primary) + scoreFlag(pair.secondary)
}
"#;

const C11_POD_BOOL_HOST: &str = r#"
#include "v04_pod_bool.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    FlagEntry on = { true, 3 };
    FlagEntry off = { false, 5 };
    if (score_flag(&on) != 30) return 1;
    if (score_flag(&off) != 5) return 2;

    /* Inject a dirty non-0/1 byte into the bool field to verify entry normalization. */
    FlagEntry dirty;
    memset(&dirty, 0, sizeof(dirty));
    unsigned char raw = 0x2Au;
    memcpy(&dirty.enabled, &raw, 1);
    dirty.code = 4;
    if (score_flag(&dirty) != 40) return 3;

    toggle_flag(&off, 2);
    unsigned char out_byte = 0;
    memcpy(&out_byte, &off.enabled, 1);
    if (out_byte != 1u || off.code != 7) return 4;

    FlagEntry out = { false, 0 };
    if (pick_enabled(NULL, &out)) return 5;
    if (pick_enabled(&on, &out)) {
        memcpy(&out_byte, &out.enabled, 1);
        if (out_byte != 1u || out.code != 4) return 6;
    } else {
        return 7;
    }

    FlagPair pair = { on, off };
    if (score_pair(&pair) != 100) return 8;

    printf("c11_v04_pod_bool ok\n");
    return 0;
}
"#;

const CPP17_POD_BOOL_HOST: &str = r#"
#include "v04_pod_bool.h"
#include <iostream>

int main() {
    FlagEntry a{ true, 2 };
    FlagEntry b{ false, 9 };
    if (score_flag(&a) != 20) return 1;
    if (score_flag(&b) != 9) return 2;
    FlagEntry out{};
    if (!pick_enabled(&a, &out) || !out.enabled || out.code != 3) return 3;
    std::cout << "cpp17_v04_pod_bool ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_v04_pod_bool_structs_and_normalizes_bytes() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_pod_bool.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, POD_BOOL_KOVEN_SRC).expect("write v04_pod_bool.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_pod_bool",
            "--out-dir",
            dist_str,
            "--export",
            "scoreFlag:score_flag",
            "--export",
            "toggleFlag:toggle_flag",
            "--export",
            "pickEnabled:pick_enabled",
            "--export",
            "scorePair:score_pair",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 pod bool build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_pod_bool.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "static_assert(sizeof(FlagEntry) == 8 && alignof(FlagEntry) == 4, \"FlagEntry ABI layout mismatch\");"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_POD_BOOL_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_pod_bool.a"))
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
        "c11_v04_pod_bool ok"
    );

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
        .arg("-lv04_pod_bool")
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
        "c11_v04_pod_bool ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_POD_BOOL_HOST).expect("write host.cpp");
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
        .arg("-lv04_pod_bool")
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
        "cpp17_v04_pod_bool ok"
    );
}
