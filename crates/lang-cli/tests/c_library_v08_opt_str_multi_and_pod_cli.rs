//! End-to-end v0.8 cross-feature matrix test mixing multiple `String?` params
//! with `inout String`, `PodStructOut`, `Direct` scalar returns, and `OpaqueHandleOut`.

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
            "koven-c-lib-v08-opt-multi-{prefix}-{}-{nanos}-{id}",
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
value class Stats(val aLen: Int, val bLen: Int, val total: Int)

class Tag(val label: String, val len: Int)

fun combineOptStats(a: String?, b: String?, inout log: String): Stats {
    var al = -1
    var bl = -1
    if (a != null) {
        al = a.length
        log = log + a
    } else {
        log = log + "_"
    }
    log = log + "|"
    if (b != null) {
        bl = b.length
        log = log + b
    } else {
        log = log + "_"
    }
    val total = (if (al >= 0) al else 0) + (if (bl >= 0) bl else 0)
    return Stats(al, bl, total)
}

fun makeTag(primary: String?, fallback: String?): Tag {
    if (primary != null) {
        return Tag("" + primary, primary.length)
    }
    if (fallback != null) {
        return Tag("" + fallback, fallback.length)
    }
    return Tag("default", 7)
}

fun tagLen(t: Tag): Int {
    return t.len
}
"#;

const C11_HOST: &str = r#"
#include "v08_opt_multi.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    Stats st = { 0, 0, 0 };
    uint8_t log[64];
    size_t len = 0;

    const uint8_t a[] = "hi";
    const uint8_t b[] = "world";
    assert(c_combine_opt_stats(a, 2, true, b, 5, true, log, sizeof(log), &len, &st) == 0);
    assert(st.aLen == 2 && st.bLen == 5 && st.total == 7);
    assert(len == 8 && memcmp(log, "hi|world", 8) == 0);

    len = 0;
    assert(c_combine_opt_stats(NULL, 0, false, b, 5, true, log, sizeof(log), &len, &st) == 0);
    assert(st.aLen == -1 && st.bLen == 5 && st.total == 5);
    assert(len == 7 && memcmp(log, "_|world", 7) == 0);

    len = 0;
    assert(c_combine_opt_stats(NULL, 0, false, NULL, 0, false, log, sizeof(log), &len, &st) == 0);
    assert(st.aLen == -1 && st.bLen == -1 && st.total == 0);
    assert(len == 3 && memcmp(log, "_|_", 3) == 0);

    /* Opaque handle created from two String? params */
    Koven_Tag *t1 = c_make_tag(a, 2, true, b, 5, true);
    assert(t1 != NULL && c_tag_len(t1) == 2);
    Tag_free(t1);

    Koven_Tag *t2 = c_make_tag(NULL, 0, false, b, 5, true);
    assert(t2 != NULL && c_tag_len(t2) == 5);
    Tag_free(t2);

    Koven_Tag *t3 = c_make_tag(NULL, 0, false, NULL, 0, false);
    assert(t3 != NULL && c_tag_len(t3) == 7);
    Tag_free(t3);

    printf("c11_v08_opt_multi ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_opt_str_multi_and_pod_matrix() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v08_opt_multi.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_opt_multi",
        "--out-dir",
        dist_str,
        "--export",
        "combineOptStats:c_combine_opt_stats",
        "--export",
        "makeTag:c_make_tag",
        "--export",
        "tagLen:c_tag_len",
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
        .arg("-lv08_opt_multi")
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
    assert_eq!(
        run_c.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run_c.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v08_opt_multi ok"
    );
}
