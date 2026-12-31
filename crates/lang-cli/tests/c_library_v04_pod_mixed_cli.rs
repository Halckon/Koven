//! End-to-end CLI tests for POD `value class` structs combining BOTH `Boolean` and `Char` fields:
//! - `MixedEntry(val enabled: Boolean, val ch: Char, val weight: Int)` and nested `MixedPair`
//! - Verifies dirty `Boolean` byte (`0xFFu`) normalization + `0/1` writeback AND Unicode scalar
//!   validation (`0xD800` / `0x110000` abort) on the same struct boundary
//! - Verifies `(Unicode, bool-normalized)` contract comments and C11/C++17 layout static assertions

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
            "koven-c-lib-v04-pod-mixed-{prefix}-{}-{nanos}-{id}",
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

const MIXED_KOVEN_SRC: &str = r#"
value class MixedEntry(val enabled: Boolean, val ch: Char, val weight: Int)
value class MixedPair(val left: MixedEntry, val right: MixedEntry)

fun scoreMixed(entry: MixedEntry): Int {
    if (!entry.enabled) {
        return 0
    }
    if (entry.ch >= 'A' && entry.ch <= 'Z') {
        return entry.weight * 2
    }
    return entry.weight
}

fun flipMixed(inout entry: MixedEntry, delta: Int) {
    entry = MixedEntry(!entry.enabled, entry.ch, entry.weight + delta)
}

fun pickMixed(opt: MixedEntry?): MixedEntry? {
    if (opt == null) {
        return null
    }
    if (opt.enabled) {
        return MixedEntry(true, opt.ch, opt.weight + 1)
    }
    return null
}

fun scoreMixedPair(pair: MixedPair): Int {
    return scoreMixed(pair.left) + scoreMixed(pair.right)
}
"#;

const C11_MIXED_HOST: &str = r#"
#include "v04_pod_mixed.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc == 2) {
        if (strcmp(argv[1], "const_surrogate") == 0) {
            MixedEntry bad = { true, 0xD800u, 5 };
            (void)score_mixed(&bad);
            return 0;
        }
        if (strcmp(argv[1], "inout_above_max") == 0) {
            MixedEntry bad = { false, 0x110000u, 5 };
            flip_mixed(&bad, 1);
            return 0;
        }
        if (strcmp(argv[1], "nested_surrogate") == 0) {
            MixedPair bad = { { true, 'A', 1 }, { false, 0xDFFFu, 2 } };
            (void)score_mixed_pair(&bad);
            return 0;
        }
    }

    MixedEntry dirty;
    memset(&dirty, 0, sizeof(dirty));
    unsigned char raw = 0xFFu;
    memcpy(&dirty.enabled, &raw, 1);
    dirty.ch = 'K';
    dirty.weight = 7;
    if (score_mixed(&dirty) != 14) return 1;

    MixedEntry off = { false, 'z', 4 };
    flip_mixed(&off, 3);
    unsigned char out_byte = 0;
    memcpy(&out_byte, &off.enabled, 1);
    if (out_byte != 1u || off.ch != 'z' || off.weight != 7) return 2;

    MixedEntry out = { false, 0, 0 };
    if (pick_mixed(NULL, &out)) return 3;
    if (!pick_mixed(&dirty, &out)) return 4;
    memcpy(&out_byte, &out.enabled, 1);
    if (out_byte != 1u || out.ch != 'K' || out.weight != 8) return 5;

    MixedPair pair = { dirty, off };
    if (score_mixed_pair(&pair) != 21) return 6;

    printf("c11_v04_pod_mixed ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_mixed_bool_char_pod_structs_and_enforces_both_guards() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_pod_mixed.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, MIXED_KOVEN_SRC).expect("write v04_pod_mixed.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_pod_mixed",
            "--out-dir",
            dist_str,
            "--export",
            "scoreMixed:score_mixed",
            "--export",
            "flipMixed:flip_mixed",
            "--export",
            "pickMixed:pick_mixed",
            "--export",
            "scoreMixedPair:score_mixed_pair",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 pod mixed build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_pod_mixed.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header
            .contains("/* Contract: arg0 non-null const MixedEntry* (Unicode, bool-normalized) */"),
        "{header}"
    );
    assert!(
        header
            .contains("/* Contract: arg0 non-null inout MixedEntry* (Unicode, bool-normalized) */"),
        "{header}"
    );
    assert!(
        header.contains(
            "/* Contract: arg0 nullable MixedEntry* (Unicode, bool-normalized); returns true if written to non-null out_val */"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "static_assert(sizeof(MixedEntry) == 12 && alignof(MixedEntry) == 4, \"MixedEntry ABI layout mismatch\");"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_MIXED_HOST).expect("write host.c");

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
        .arg(dist.join("libv04_pod_mixed.a"))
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
        "c11_v04_pod_mixed ok"
    );

    let expected_msg = "invalid Unicode scalar value passed to C ABI Char parameter";
    for mode in ["const_surrogate", "inout_above_max", "nested_surrogate"] {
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
}
