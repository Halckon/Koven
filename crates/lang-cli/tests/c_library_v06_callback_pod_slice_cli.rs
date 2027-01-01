//! End-to-end C11 CLI test for C ABI v0.6 callbacks accepting read-only
//! POD value class slice views (`List<S>` / `Array<S>` -> `const S *, size_t`).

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
            "koven-c-lib-v06-cb-pod-slice-{prefix}-{}-{nanos}-{id}",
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
value class Item(val weight: Int, val enabled: Boolean)

fun inspectItems(items: List<Item>, factor: Short, cb: (List<Item>, Short) -> Int): Int {
    return cb(items, factor)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_pod_slice.h"
#include <stdint.h>
#include <stdio.h>

static int32_t sum_items(const Item *ptr, size_t len, int16_t factor, void *ud) {
    int32_t base = *(const int32_t *)ud;
    int32_t total = base;
    for (size_t i = 0; i < len; ++i) {
        if (ptr[i].enabled) {
            total += ptr[i].weight;
        }
    }
    return total * (int32_t)factor;
}

int main(void) {
    int32_t base = 2;
    // Empty NULL+0 slice -> 2 * (-3) = -6
    if (c_inspect_items(NULL, 0, -3, sum_items, &base) != -6) {
        return 1;
    }
    Item items[3] = {
        { 10, true },
        { 50, false },
        { 5, true },
    };
    // (2 + 10 + 5) * (-2) = -34
    int32_t got = c_inspect_items(items, 3, -2, sum_items, &base);
    if (got != -34) {
        fprintf(stderr, "got=%d\n", got);
        return 2;
    }
    printf("v06_callback_pod_slice ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_with_pod_struct_slice_view() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_pod_slice.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_pod_slice",
        "--out-dir",
        dist_str,
        "--export",
        "inspectItems:c_inspect_items",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_pod_slice.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "int32_t (*arg2_fn)(const Item *, size_t, int16_t, void *user_data), void *arg2_data"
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
        .arg(dist.join("libv06_cb_pod_slice.a"))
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
        "v06_callback_pod_slice ok"
    );
}
