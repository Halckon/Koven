//! End-to-end C11 + C++17 strict-pedantic header compatibility test for a single
//! combined C ABI v0.6 library exporting every major v0.6 surface together.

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
            "koven-c-lib-v06-hdr-{prefix}-{}-{nanos}-{id}",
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
value class Meta(val id: Int, val active: Boolean, val ch: Char)
class Handle(val n: Int)

fun openHandle(inout label: String): Handle {
    val n = label.length
    label = label + "!"
    return Handle(n)
}

fun callPodSlice(xs: List<Meta>, cb: (List<Meta>) -> Int): Int {
    return cb(xs)
}

fun callScalarSlice(xs: List<Int>, cb: (List<Int>) -> Meta?): Meta? {
    return cb(xs)
}

fun callStringRoundtrip(s: String, cb: (String) -> String): String {
    return cb(s)
}

fun callPodRet(m: Meta, h: Handle, cb: (Meta, Handle, Int?, Meta?) -> Meta): Meta {
    return cb(m, h, 42, m)
}
"#;

const C11_HOST: &str = r#"
#include "v06_mega_hdr.h"
#include "v06_mega_hdr.h" /* verify idempotent include guard */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t cb_pod_slice(const Meta *ptr, size_t len, void *ud) {
    (void)ud;
    int32_t acc = 0;
    for (size_t i = 0; i < len; ++i) {
        acc += ptr[i].active ? ptr[i].id : -ptr[i].id;
    }
    return acc;
}

static bool cb_scalar_slice(const int32_t *ptr, size_t len, Meta *out_val, void *ud) {
    (void)ud;
    if (len == 0) {
        return false;
    }
    out_val->id = ptr[0];
    out_val->active = true;
    out_val->ch = 'A';
    return true;
}

static int32_t cb_str(
    const uint8_t *in_ptr,
    size_t in_len,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    (void)ud;
    *out_len = in_len;
    if (out_cap < in_len) {
        return 1;
    }
    if (in_len > 0) {
        memcpy(out_ptr, in_ptr, in_len);
    }
    return 0;
}

static void cb_pod_ret(
    const Meta *m,
    const Koven_Handle *h,
    const int32_t *opt_n,
    const Meta *opt_m,
    Meta *out_val,
    void *ud
) {
    (void)h;
    (void)ud;
    out_val->id = m->id + (opt_n ? *opt_n : 0) + (opt_m ? opt_m->id : 0);
    out_val->active = m->active;
    out_val->ch = m->ch;
}

int main(void) {
    uint8_t label[16] = "abc";
    size_t label_len = 3;
    Koven_Handle *h = NULL;
    if (c_open_handle(label, sizeof(label), &label_len, &h) != 0 || !h || label_len != 4) {
        return 1;
    }

    Meta items[2] = { { 5, true, 'x' }, { 2, false, 'y' } };
    if (c_call_pod_slice(items, 2, cb_pod_slice, NULL) != 3) {
        Handle_free(h);
        return 2;
    }

    int32_t nums[2] = { 9, 1 };
    Meta out_m = { 0, false, 0 };
    if (!c_call_scalar_slice(nums, 2, cb_scalar_slice, NULL, &out_m) || out_m.id != 9) {
        Handle_free(h);
        return 3;
    }

    uint8_t sbuf[16];
    size_t slen = 0;
    if (c_call_string_rt((const uint8_t *)"ok", 2, cb_str, NULL, sbuf, sizeof(sbuf), &slen) != 0
        || slen != 2) {
        Handle_free(h);
        return 4;
    }

    Meta ret_m = { 0, false, 0 };
    c_call_pod_ret(&items[0], h, cb_pod_ret, NULL, &ret_m);
    Handle_free(h);
    if (ret_m.id != 52 || !ret_m.active || ret_m.ch != 'x') {
        return 5;
    }
    printf("c11 ok\n");
    return 0;
}
"#;

const CPP17_HOST: &str = r#"
#include "v06_mega_hdr.h"
#include <cstdint>
#include <cstdio>
#include <cstring>

int main() {
    uint8_t label[16] = "hi";
    size_t label_len = 2;
    Koven_Handle *raw = nullptr;
    if (c_open_handle(label, sizeof(label), &label_len, &raw) != 0 || !raw || label_len != 3) {
        return 1;
    }
    Handle_free(raw);

    Meta m{ 7, true, 'Z' };
    Meta out_m{};
    auto fn = [](const Meta *pm, const Koven_Handle *, const int32_t *opt_n, const Meta *opt_m, Meta *out_val, void *) {
        out_val->id = pm->id + (opt_n ? *opt_n : 0) + (opt_m ? opt_m->id : 0);
        out_val->active = pm->active;
        out_val->ch = pm->ch;
    };
    Koven_Handle *h = nullptr;
    label_len = 2;
    if (c_open_handle(label, sizeof(label), &label_len, &h) != 0 || !h) {
        return 2;
    }
    c_call_pod_ret(&m, h, fn, nullptr, &out_m);
    Handle_free(h);
    if (out_m.id != 56 || !out_m.active || out_m.ch != 'Z') {
        return 3;
    }
    std::printf("cpp17 ok\n");
    return 0;
}
"#;

#[test]
fn cli_v06_combined_header_compiles_strict_c11_and_cpp17() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("mega.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_mega_hdr",
        "--out-dir",
        dist_str,
        "--export",
        "openHandle:c_open_handle",
        "--export",
        "callPodSlice:c_call_pod_slice",
        "--export",
        "callScalarSlice:c_call_scalar_slice",
        "--export",
        "callStringRoundtrip:c_call_string_rt",
        "--export",
        "callPodRet:c_call_pod_ret",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_mega_hdr.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(header.contains("_Static_assert("), "{header}");
    assert!(header.contains("static_assert("), "{header}");

    let c_src = dir.path().join("host.c");
    fs::write(&c_src, C11_HOST).expect("write host.c");
    let c_exe = dir.path().join("host_c");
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
        .arg(&c_src)
        .arg(dist.join("libv06_mega_hdr.a"))
        .arg("-o")
        .arg(&c_exe)
        .output()
        .expect("compile C11");
    assert!(
        cc.status.success(),
        "C11 failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let c_run = Command::new(&c_exe).output().expect("run C11");
    assert_eq!(c_run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&c_run.stdout).trim(), "c11 ok");

    let cpp_src = dir.path().join("host.cpp");
    fs::write(&cpp_src, CPP17_HOST).expect("write host.cpp");
    let cpp_exe = dir.path().join("host_cpp");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist_str,
        ])
        .arg(&cpp_src)
        .arg(dist.join("libv06_mega_hdr.a"))
        .arg("-o")
        .arg(&cpp_exe)
        .output()
        .expect("compile C++17");
    assert!(
        cxx.status.success(),
        "C++17 failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let cpp_run = Command::new(&cpp_exe).output().expect("run C++17");
    assert_eq!(cpp_run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&cpp_run.stdout).trim(), "cpp17 ok");
}
