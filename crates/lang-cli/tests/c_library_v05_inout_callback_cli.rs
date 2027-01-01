//! End-to-end CLI tests combining C ABI v0.5 `inout String` with read-only synchronous callbacks,
//! plus `(Char) -> Int` and `(Boolean) -> Boolean` callback parameter/return shapes.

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
            "koven-c-lib-v05-inout-cb-{prefix}-{}-{nanos}-{id}",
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

const INOUT_CB_KOVEN_SRC: &str = r#"
fun transformWithCallback(inout s: String, cb: (Int) -> Int): Int {
    val before = s.length
    s = s + "!"
    return cb(before)
}

fun charToScore(c: Char, cb: (Char) -> Int): Int {
    return cb(c)
}

fun flipBool(flag: Boolean, cb: (Boolean) -> Boolean): Boolean {
    return cb(flag)
}
"#;

const C11_INOUT_CB_HOST: &str = r#"
#include "v05_inout_cb.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t scale_len(int32_t n, void *user_data) {
    int32_t mult = *(const int32_t *)user_data;
    return n * mult;
}

static int32_t score_char(uint32_t c, void *user_data) {
    int32_t bonus = *(const int32_t *)user_data;
    return (int32_t)c + bonus;
}

static bool negate_cb(bool b, void *user_data) {
    bool invert = *(const bool *)user_data;
    return invert ? !b : b;
}

int main(void) {
    // 1. inout String + read-only callback + scalar out_val:
    //    Probe with small buffer first (status == 1, required length == 6).
    int32_t mult = 10;
    uint8_t small[4] = { 'h', 'e', 'l', 'l' };
    size_t len = 4;
    int32_t out = -1;
    int32_t rc = c_transform_cb(small, sizeof(small), &len, scale_len, &mult, &out);
    if (rc != 1 || len != 5 || out != 40) {
        fprintf(stderr, "small buffer mismatch: rc=%d len=%zu out=%d\n", rc, len, out);
        return 1;
    }

    uint8_t full[16] = "koven";
    len = 5;
    out = -1;
    rc = c_transform_cb(full, sizeof(full), &len, scale_len, &mult, &out);
    if (rc != 0 || len != 6 || memcmp(full, "koven!", 6) != 0 || out != 50) {
        fprintf(stderr, "full buffer mismatch: rc=%d len=%zu out=%d\n", rc, len, out);
        return 2;
    }

    // 2. (Char) -> Int callback parameter with ASCII and non-BMP Unicode scalar
    int32_t bonus = 10;
    if (c_char_score((uint32_t)'A', score_char, &bonus) != 75) {
        fprintf(stderr, "ASCII char_score mismatch\n");
        return 3;
    }
    if (c_char_score(0x1F680u, score_char, &bonus) != 0x1F680 + 10) {
        fprintf(stderr, "Emoji char_score mismatch\n");
        return 4;
    }

    // 3. (Boolean) -> Boolean callback round-trip
    bool invert = true;
    if (c_flip_bool(true, negate_cb, &invert) != false || c_flip_bool(false, negate_cb, &invert) != true) {
        fprintf(stderr, "flip_bool(invert=true) mismatch\n");
        return 5;
    }
    invert = false;
    if (c_flip_bool(true, negate_cb, &invert) != true || c_flip_bool(false, negate_cb, &invert) != false) {
        fprintf(stderr, "flip_bool(invert=false) mismatch\n");
        return 6;
    }

    printf("c11_v05_inout_cb ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_inout_string_with_callback_and_char_bool_callbacks() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_inout_cb.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, INOUT_CB_KOVEN_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_inout_cb",
            "--out-dir",
            dist_str,
            "--export",
            "transformWithCallback:c_transform_cb",
            "--export",
            "charToScore:c_char_score",
            "--export",
            "flipBool:c_flip_bool",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 inout+cb build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_inout_cb.h")).expect("read header");
    assert!(
        header.contains("#include <stdbool.h>") && header.contains("#include <stddef.h>"),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_transform_cb(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, int32_t (*arg1_fn)(int32_t, void *user_data), void *arg1_data, int32_t *out_val);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_INOUT_CB_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_inout_cb.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v05_inout_cb ok"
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
        .arg("-lv05_inout_cb")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared");
    assert!(cc_shared.status.success());
    let run_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_shared.stdout).trim(),
        "c11_v05_inout_cb ok"
    );
}
