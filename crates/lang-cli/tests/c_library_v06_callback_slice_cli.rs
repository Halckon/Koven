//! End-to-end C11 CLI test for C ABI v0.6 callbacks accepting read-only
//! scalar slice views (`List<T>` / `Array<T>` -> `const T *, size_t`).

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
            "koven-c-lib-v06-cb-slice-{prefix}-{}-{nanos}-{id}",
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
fun inspectInts(xs: List<Int>, scale: Byte, cb: (List<Int>, Byte) -> Int): Int {
    return cb(xs, scale)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_slice.h"
#include <stdint.h>
#include <stdio.h>

static int32_t sum_scaled(const int32_t *ptr, size_t len, int8_t scale, void *ud) {
    int32_t bias = *(const int32_t *)ud;
    int32_t total = bias;
    for (size_t i = 0; i < len; ++i) {
        total += ptr[i];
    }
    return total * (int32_t)scale;
}

int main(void) {
    int32_t bias = 1;
    // Empty NULL+0 slice: (1) * (-2) = -2
    if (c_inspect_ints(NULL, 0, -2, sum_scaled, &bias) != -2) {
        return 1;
    }
    int32_t data[3] = { 10, 20, 30 };
    // (1 + 60) * (-3) = -183 (verifies signext Byte after expanded 2-slot slice)
    int32_t got = c_inspect_ints(data, 3, -3, sum_scaled, &bias);
    if (got != -183) {
        fprintf(stderr, "got=%d\n", got);
        return 2;
    }
    printf("v06_callback_slice ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_with_scalar_slice_view() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_slice.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_slice",
        "--out-dir",
        dist_str,
        "--export",
        "inspectInts:c_inspect_ints",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains(
            "int32_t (*arg2_fn)(const int32_t *, size_t, int8_t, void *user_data), void *arg2_data"
        ),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host");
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
        .arg(dist.join("libv06_cb_slice.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_callback_slice ok"
    );
}
