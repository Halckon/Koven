//! End-to-end C11 stress test combining major C ABI v0.6 features in a single export:
//! - `inout String` mutated in place
//! - borrowed `OpaqueHandle` input and owned `OpaqueHandle` return
//! - read-only `List<PodStruct>` slice view
//! - synchronous callback receiving `(const PodStruct *, size_t)` and `StringView`,
//!   returning `String` via the 2-stage caller buffer protocol
//! - looped 300 iterations to exercise ownership and buffer lifecycles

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
            "koven-c-lib-v06-mixed-stress-{prefix}-{}-{nanos}-{id}",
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
value class Metric(val id: Int, val weight: Int)

class Receipt(val total: Int, val tagLen: Int)

fun makeReceipt(total: Int, tagLen: Int): Receipt {
    return Receipt(total, tagLen)
}

fun receiptTotal(r: Receipt): Int {
    return r.total
}

fun receiptTagLen(r: Receipt): Int {
    return r.tagLen
}

fun processBatch(
    inout label: String,
    prev: Receipt,
    items: List<Metric>,
    cb: (List<Metric>, String) -> String
): Receipt {
    var sum = prev.total
    for (item in items) {
        sum = sum + item.id * item.weight
    }
    val nextLabel = cb(items, label)
    val nextLen = nextLabel.length
    label = nextLabel
    return Receipt(sum, nextLen)
}
"#;

const C11_HOST: &str = r#"
#include "v06_mixed_stress.h"
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    int32_t calls;
} CbState;

static int32_t format_cb(
    const Metric *items,
    size_t items_len,
    const uint8_t *label_ptr,
    size_t label_len,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    CbState *st = (CbState *)ud;
    if (out_cap == 0) {
        st->calls += 1;
    }
    int32_t checksum = 0;
    for (size_t i = 0; i < items_len; ++i) {
        checksum += items[i].id + items[i].weight;
    }
    char tmp[128];
    int n = snprintf(
        tmp,
        sizeof(tmp),
        "%.*s#%d",
        (int)label_len,
        (const char *)label_ptr,
        checksum
    );
    if (n < 0 || (size_t)n >= sizeof(tmp)) {
        return 2;
    }
    size_t needed = (size_t)n;
    *out_len = needed;
    if (out_cap < needed) {
        return 1;
    }
    memcpy(out_ptr, tmp, needed);
    return 0;
}

int main(void) {
    const Metric items[3] = {
        { .id = 2, .weight = 5 },   // prod 10, sum 7
        { .id = 3, .weight = 4 },   // prod 12, sum 7
        { .id = 1, .weight = 8 },   // prod  8, sum 9 -> total prod=30, checksum=23
    };

    CbState state = { .calls = 0 };
    Koven_Receipt *cur = c_make_receipt(100, 0);
    if (!cur) return 1;

    for (int i = 0; i < 300; ++i) {
        const char *seed = (i % 2 == 0) ? "ok" : "v6";
        uint8_t buf[64];
        size_t buf_len = 2;
        memcpy(buf, seed, buf_len);
        Koven_Receipt *next = NULL;
        int32_t st = c_process_batch(
            buf,
            sizeof(buf),
            &buf_len,
            cur,
            items,
            3,
            format_cb,
            &state,
            &next
        );
        Receipt_free(cur);
        if (st != 0 || !next) return 2;
        cur = next;

        const char *expected = (i % 2 == 0) ? "ok#23" : "v6#23";
        if (buf_len != 5 || memcmp(buf, expected, 5) != 0) return 3;
        if (c_receipt_tag_len(cur) != 5) return 4;
        if (c_receipt_total(cur) != 100 + 30 * (i + 1)) return 5;
    }

    // Verify status == 1 (buffer_too_small) still writes required length and owned handle.
    {
        uint8_t small[2] = { 'o', 'k' };
        size_t small_len = 2;
        Koven_Receipt *short_next = NULL;
        int32_t st = c_process_batch(
            small,
            sizeof(small),
            &small_len,
            cur,
            items,
            3,
            format_cb,
            &state,
            &short_next
        );
        if (st != 1 || small_len != 5 || !short_next) return 7;
        if (c_receipt_total(short_next) != 100 + 30 * 301 || c_receipt_tag_len(short_next) != 5) {
            Receipt_free(short_next);
            return 8;
        }
        Receipt_free(short_next);
    }

    Receipt_free(cur);
    if (state.calls != 301) return 6;

    printf("v06_mixed_stress ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_mixed_inout_handle_pod_slice_string_cb_stress() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("mixed_stress.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_mixed_stress",
        "--out-dir",
        dist_str,
        "--export",
        "makeReceipt:c_make_receipt",
        "--export",
        "receiptTotal:c_receipt_total",
        "--export",
        "receiptTagLen:c_receipt_tag_len",
        "--export",
        "processBatch:c_process_batch",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_mixed_stress.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains("const Metric *arg2_ptr, size_t arg2_len"),
        "{header}"
    );
    assert!(
        header.contains(
            "int32_t (*arg3_fn)(const Metric *, size_t, const uint8_t *, size_t, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data)"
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
        .arg(dist.join("libv06_mixed_stress.a"))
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
        "v06_mixed_stress ok"
    );
}
