//! Edge-case end-to-end CLI tests for C ABI v0.5 read-only synchronous borrowed callbacks:
//! - `(Int) -> Char` callback return Unicode scalar validation (`'Z'`, `U+1F680` pass;
//!   surrogate `0xD800` and out-of-range `0x110000` abort at runtime)
//! - Multiple distinct callbacks in a single exported function with independent `user_data`
//! - C11 static/shared host verification.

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
            "koven-c-lib-v05-cb-edge-{prefix}-{}-{nanos}-{id}",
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

const CALLBACK_EDGE_KOVEN_SRC: &str = r#"
fun mapChar(code: Int, cb: (Int) -> Char): Char {
    return cb(code)
}

fun combineCallbacks(x: Int, f: (Int) -> Int, g: (Int) -> Int): Int {
    return f(x) + g(x)
}
"#;

const C11_CALLBACK_EDGE_HOST: &str = r#"
#include "v05_cb_edge.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static uint32_t echo_char_cb(int32_t code, void *user_data) {
    uint32_t offset = *(const uint32_t *)user_data;
    return (uint32_t)code + offset;
}

static int32_t mul_cb(int32_t x, void *user_data) {
    return x * (*(const int32_t *)user_data);
}

static int32_t add_cb(int32_t x, void *user_data) {
    return x + (*(const int32_t *)user_data);
}

int main(int argc, char **argv) {
    uint32_t zero = 0u;
    if (argc == 2 && strcmp(argv[1], "bad_surrogate") == 0) {
        (void)c_map_char(0xD800, echo_char_cb, &zero);
        return 0;
    }
    if (argc == 2 && strcmp(argv[1], "bad_range") == 0) {
        (void)c_map_char(0x110000, echo_char_cb, &zero);
        return 0;
    }

    // Valid ASCII and non-BMP Unicode scalar values through callback return trampoline
    uint32_t offset = 1u;
    uint32_t c1 = c_map_char((int32_t)'Y', echo_char_cb, &offset);
    if (c1 != (uint32_t)'Z') {
        fprintf(stderr, "ASCII Char callback mismatch: 0x%x\n", c1);
        return 1;
    }
    uint32_t c2 = c_map_char(0x1F680, echo_char_cb, &zero);
    if (c2 != 0x1F680u) {
        fprintf(stderr, "Emoji Char callback mismatch: 0x%x\n", c2);
        return 2;
    }

    // Two distinct callbacks with separate user_data pointers in the same call
    int32_t factor = 3;
    int32_t bias = 100;
    int32_t combined = c_combine_callbacks(10, mul_cb, &factor, add_cb, &bias);
    if (combined != 140) {
        fprintf(stderr, "combine_callbacks mismatch: %d\n", combined);
        return 3;
    }

    printf("c11_v05_cb_edge ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_callback_char_unicode_and_multi_callback() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_cb_edge.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, CALLBACK_EDGE_KOVEN_SRC).expect("write v05_cb_edge.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_cb_edge",
            "--out-dir",
            dist_str,
            "--export",
            "mapChar:c_map_char",
            "--export",
            "combineCallbacks:c_combine_callbacks",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.5 cb edge build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_cb_edge.h")).expect("read header");
    assert!(
        header.contains(
            "KOVEN_API uint32_t c_map_char(int32_t arg0, uint32_t (*arg1_fn)(int32_t, void *user_data), void *arg1_data);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_combine_callbacks(int32_t arg0, int32_t (*arg1_fn)(int32_t, void *user_data), void *arg1_data, int32_t (*arg2_fn)(int32_t, void *user_data), void *arg2_data);"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_CALLBACK_EDGE_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_cb_edge.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_ok = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_ok.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout).trim(),
        "c11_v05_cb_edge ok"
    );

    for probe in ["bad_surrogate", "bad_range"] {
        let abort_out = Command::new(&c_static_exe)
            .arg(probe)
            .output()
            .expect("run Unicode probe");
        assert!(!abort_out.status.success(), "expected abort for {probe}");
        let stderr = String::from_utf8_lossy(&abort_out.stderr);
        assert!(
            stderr.contains("Unicode scalar"),
            "probe `{probe}` expected Unicode scalar abort message, got:\n{stderr}"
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
        .arg("-lv05_cb_edge")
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
        "c11_v05_cb_edge ok"
    );
}
