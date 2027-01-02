//! Cross-feature matrix test mixing `List<Int>?`, `List<Point>?`, and `String?`
//! with `inout String`, `PodStructOut`, `StringBuffer`, and `NullableStringBuffer`
//! (`0/1/2/3` status bitmask) plus `nm -gU` export whitelist.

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
            "koven-c-lib-v08-opt-slice-mat-{prefix}-{}-{nanos}-{id}",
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
value class Point(val x: Int, val y: Int)
value class Summary(val intSum: Int, val ptSum: Int, val presentMask: Int)

fun summarizeSlices(
    xs: List<Int>?,
    pts: List<Point>?,
    inout note: String
): Summary {
    var mask = 0
    var isum = 0
    var psum = 0
    if (xs != null) {
        mask = mask + 1
        for (v in xs) {
            isum = isum + v
        }
        note = note + "I"
    } else {
        note = note + "-"
    }
    if (pts != null) {
        mask = mask + 2
        for (p in pts) {
            psum = psum + p.x + p.y
        }
        note = note + "P"
    } else {
        note = note + "-"
    }
    return Summary(isum, psum, mask)
}

fun sliceTagOrNull(
    xs: List<Int>?,
    tag: String?,
    inout log: String
): String? {
    if (xs != null) {
        if (tag != null) {
            log = log + ":hit"
            return "" + tag
        }
        log = log + ":empty"
        return ""
    }
    log = log + ":miss"
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_slice_mat.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    int32_t xs[] = { 3, 4, 5 };
    Point pts[] = { { 1, 10 }, { 2, 20 } };
    Summary sm = { 0, 0, 0 };
    uint8_t note[32] = "s:";
    size_t nlen = 2;

    /* Both present */
    assert(c_summarize_slices(xs, 3, true, pts, 2, true, note, sizeof(note), &nlen, &sm) == 0);
    assert(sm.intSum == 12 && sm.ptSum == 33 && sm.presentMask == 3);
    assert(nlen == 4 && memcmp(note, "s:IP", 4) == 0);

    /* Only pts present */
    nlen = 2;
    assert(c_summarize_slices(NULL, 0, false, pts, 2, true, note, sizeof(note), &nlen, &sm) == 0);
    assert(sm.intSum == 0 && sm.ptSum == 33 && sm.presentMask == 2);
    assert(nlen == 4 && memcmp(note, "s:-P", 4) == 0);

    /* Neither present */
    nlen = 2;
    assert(c_summarize_slices(NULL, 0, false, NULL, 0, false, note, sizeof(note), &nlen, &sm) == 0);
    assert(sm.intSum == 0 && sm.ptSum == 0 && sm.presentMask == 0);
    assert(nlen == 4 && memcmp(note, "s:--", 4) == 0);

    /* Status 0: present & fits */
    const uint8_t tag[] = "你好";
    uint8_t log0[32] = "x";
    size_t l0 = 1;
    uint8_t o0[16];
    size_t ol0 = 0;
    assert(c_slice_tag_or_null(xs, 3, true, tag, 6, true, log0, sizeof(log0), &l0, o0, sizeof(o0), &ol0) == 0);
    assert(l0 == 5 && memcmp(log0, "x:hit", 5) == 0);
    assert(ol0 == 6 && memcmp(o0, "你好", 6) == 0);

    /* Status 1: present & return buffer too small */
    uint8_t log1[32] = "x";
    size_t l1 = 1;
    uint8_t o1[2];
    size_t ol1 = 0;
    assert(c_slice_tag_or_null(xs, 3, true, tag, 6, true, log1, sizeof(log1), &l1, o1, sizeof(o1), &ol1) == 1);
    assert(l1 == 5 && memcmp(log1, "x:hit", 5) == 0);
    assert(ol1 == 6);

    /* Status 2: null & inout fits, out_len untouched */
    uint8_t log2[32] = "x";
    size_t l2 = 1;
    size_t ol2 = 0x4444;
    assert(c_slice_tag_or_null(NULL, 0, false, tag, 6, true, log2, sizeof(log2), &l2, NULL, 0, &ol2) == 2);
    assert(l2 == 6 && memcmp(log2, "x:miss", 6) == 0);
    assert(ol2 == 0x4444);

    /* Status 3: null & inout too small, out_len untouched */
    uint8_t log3[2] = "x";
    size_t l3 = 1;
    size_t ol3 = 0x5555;
    assert(c_slice_tag_or_null(NULL, 0, false, tag, 6, true, log3, sizeof(log3), &l3, NULL, 0, &ol3) == 3);
    assert(l3 == 6);
    assert(ol3 == 0x5555);

    printf("c11_v08_opt_slice_mat ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_nullable_slice_inout_matrix() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v08_opt_slice_mat.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_opt_slice_mat",
        "--out-dir",
        dist_str,
        "--export",
        "summarizeSlices:c_summarize_slices",
        "--export",
        "sliceTagOrNull:c_slice_tag_or_null",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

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
        .arg("-lv08_opt_slice_mat")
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
    let run = Command::new(&exe_c).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v08_opt_slice_mat ok"
    );

    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libv08_opt_slice_mat.dylib"
    } else {
        "libv08_opt_slice_mat.so"
    });
    let expected_symbols: BTreeSet<String> = ["c_summarize_slices", "c_slice_tag_or_null"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        exported_global_symbols(&shared_path),
        expected_symbols,
        "shared library exported unexpected symbols"
    );
}
