//! End-to-end C11 CLI test for C ABI v0.6:
//! - Multiple distinct callbacks in the same exported function with independent `user_data`
//! - Non-zero non-1 `bool` byte returned from C callback normalized to Koven `true`
//! - Combined `StringView` callback input + 2-stage `String` buffer callback return round-trip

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
            "koven-c-lib-v06-cb-multi-{prefix}-{}-{nanos}-{id}",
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
fun combineCallbacks(
    x: Int,
    mapFn: (Int) -> Int,
    predFn: (Int) -> Boolean
): Int {
    val mapped = mapFn(x)
    if (predFn(mapped)) {
        return mapped + 100
    } else {
        return -mapped
    }
}

fun transformString(s: String, fnCb: (String) -> String): String {
    return fnCb(s)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_multi.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t mul_and_add(int32_t x, void *ud) {
    const int32_t *cfg = (const int32_t *)ud;
    return x * cfg[0] + cfg[1];
}

static uint8_t non_zero_bool_pred_raw(int32_t v, void *ud) {
    int32_t threshold = *(const int32_t *)ud;
    return (v >= threshold) ? 0x2A : 0x00; // intentionally return even non-zero byte 0x2A
}

static int32_t append_bang(
    const uint8_t *in_ptr,
    size_t in_len,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    uint8_t suffix = *(const uint8_t *)ud;
    size_t need = (in_len == 0) ? 0 : (in_len + 1);
    *out_len = need;
    if (out_cap < need) {
        return 1;
    }
    if (need > 0) {
        memcpy(out_ptr, in_ptr, in_len);
        out_ptr[in_len] = suffix;
    }
    return 0;
}

int main(void) {
    int32_t map_cfg[2] = { 3, 5 }; // 3*4 + 5 = 17
    int32_t thresh_hit = 10;
    int32_t thresh_miss = 20;
    union {
        uint8_t (*raw)(int32_t, void *);
        bool (*typed)(int32_t, void *);
    } pred_cast = { .raw = non_zero_bool_pred_raw };
    bool (*pred_fn)(int32_t, void *) = pred_cast.typed;

    int32_t r1 = c_combine_callbacks(4, mul_and_add, map_cfg, pred_fn, &thresh_hit);
    if (r1 != 117) {
        fprintf(stderr, "r1=%d expected=117\n", r1);
        return 1;
    }
    int32_t r2 = c_combine_callbacks(4, mul_and_add, map_cfg, pred_fn, &thresh_miss);
    if (r2 != -17) {
        fprintf(stderr, "r2=%d expected=-17\n", r2);
        return 2;
    }

    uint8_t suffix = '!';
    uint8_t buf[64];
    size_t out_len = 0;

    // Empty NULL+0 input -> empty output
    if (c_transform_string(NULL, 0, append_bang, &suffix, buf, sizeof(buf), &out_len) != 0
        || out_len != 0) {
        return 3;
    }
    // ASCII + multi-byte UTF-8 loop
    const uint8_t utf8_in[] = { 0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD }; // "你好"
    const uint8_t utf8_exp[] = { 0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD, '!' };
    for (int i = 0; i < 300; ++i) {
        if (i % 2 == 0) {
            if (c_transform_string((const uint8_t *)"hi", 2, append_bang, &suffix, buf, sizeof(buf), &out_len) != 0
                || out_len != 3 || memcmp(buf, "hi!", 3) != 0) {
                return 4;
            }
        } else {
            if (c_transform_string(utf8_in, sizeof(utf8_in), append_bang, &suffix, buf, sizeof(buf), &out_len) != 0
                || out_len != sizeof(utf8_exp) || memcmp(buf, utf8_exp, sizeof(utf8_exp)) != 0) {
                return 5;
            }
        }
    }
    printf("v06_callback_multi ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_multi_callback_and_string_roundtrip() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_multi.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_multi",
        "--out-dir",
        dist_str,
        "--export",
        "combineCallbacks:c_combine_callbacks",
        "--export",
        "transformString:c_transform_string",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_multi.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("bool-normalized"), "{header}");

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
        .arg(dist.join("libv06_cb_multi.a"))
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
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_callback_multi ok"
    );
}
