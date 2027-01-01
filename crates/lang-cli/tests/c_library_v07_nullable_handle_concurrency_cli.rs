//! Multi-threaded `pthread` stress test for v0.7 nullable opaque handles (`T?`) across
//! parameters, standalone returns, `inout String` (`0/1/2/3` bitmask), and callbacks.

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
            "koven-c-lib-v07-opt-handle-mt-{prefix}-{}-{nanos}-{id}",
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
class Item(var n: Int)

fun makeOptItem(inout tag: String, n: Int): Item? {
    if (n < 0) {
        tag = tag + ":none"
        return null
    }
    tag = tag + ":some"
    return Item(n)
}

fun inspectItem(it: Item?, cb: (Item?) -> Int): Int {
    return cb(it)
}
"#;

const C11_HOST: &str = r#"
#include "v07_opt_handle_mt.h"
#include <assert.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    int32_t tid;
} WorkerArg;

static int32_t cb_sum(const Koven_Item *it, void *user_data) {
    int32_t base = *(const int32_t *)user_data;
    if (it == NULL) {
        return base;
    }
    return base + 1;
}

static void *worker(void *arg) {
    const WorkerArg *w = (const WorkerArg *)arg;
    for (int32_t i = 0; i < 500; ++i) {
        int32_t val = (i % 2 == 0) ? (w->tid * 1000 + i) : -1;
        uint8_t buf[16] = "w";
        size_t len = 1;
        Koven_Item *it = NULL;
        int32_t st = c_make_opt_item(buf, sizeof(buf), &len, val, &it);
        int32_t base = w->tid + i;
        if (val < 0) {
            assert(st == 2 && len == 6 && memcmp(buf, "w:none", 6) == 0);
            assert(c_inspect_item(NULL, cb_sum, &base) == base);
        } else {
            assert(st == 0 && it != NULL && len == 6 && memcmp(buf, "w:some", 6) == 0);
            assert(c_inspect_item(it, cb_sum, &base) == base + 1);
            Item_free(it);
        }
    }
    return NULL;
}

int main(void) {
    pthread_t threads[4];
    WorkerArg args[4];
    for (int i = 0; i < 4; ++i) {
        args[i].tid = i + 1;
        assert(pthread_create(&threads[i], NULL, worker, &args[i]) == 0);
    }
    for (int i = 0; i < 4; ++i) {
        assert(pthread_join(threads[i], NULL) == 0);
    }
    printf("c11_v07_opt_handle_mt ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_nullable_opaque_handle_concurrency() {
    let dir = TempDir::create("mt");
    let ko = dir.path().join("v07_opt_handle_mt.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_opt_handle_mt",
        "--out-dir",
        dist_str,
        "--export",
        "makeOptItem:c_make_opt_item",
        "--export",
        "inspectItem:c_inspect_item",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host_mt");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-pthread",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_opt_handle_mt")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 mt host");
    assert!(
        cc.status.success(),
        "C11 mt link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 mt host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 mt run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_opt_handle_mt ok"
    );
}
