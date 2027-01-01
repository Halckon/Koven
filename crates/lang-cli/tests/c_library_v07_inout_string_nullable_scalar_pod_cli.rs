//! End-to-end v0.7 test for `inout String` combined with `NullableScalarOut` (`Int?`, `Boolean?`)
//! and `NullablePodStructOut` (`Pair?` with `Boolean` field), verifying the unified `0/1/2/3`
//! bitmask status protocol (`bit 0 = buffer_too_small`, `bit 1 = return_is_null`) and `out_val`
//! write/untouched semantics.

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
            "koven-c-lib-v07-io-null-{prefix}-{}-{nanos}-{id}",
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
value class FlaggedVal(val num: Int, val ok: Boolean)

fun inoutOptInt(inout s: String, give: Boolean, v: Int): Int? {
    s = s + ":i"
    if (give) {
        return v
    }
    return null
}

fun inoutOptBool(inout s: String, give: Boolean, flag: Boolean): Boolean? {
    s = s + ":b"
    if (give) {
        return flag
    }
    return null
}

fun inoutOptPod(inout s: String, give: Boolean, num: Int, ok: Boolean): FlaggedVal? {
    s = s + ":p"
    if (give) {
        return FlaggedVal(num, ok)
    }
    return null
}
"#;

const C11_HOST: &str = r#"
#include "v07_io_null.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    /* Int?: 0 = ok & present */
    uint8_t b0[16] = "a";
    size_t l0 = 1;
    int32_t v0 = -999;
    assert(c_inout_opt_int(b0, sizeof(b0), &l0, true, 42, &v0) == 0);
    assert(l0 == 3 && memcmp(b0, "a:i", 3) == 0 && v0 == 42);

    /* Int?: 1 = overflow & present (out_val still written) */
    uint8_t b1[1] = { 'a' };
    size_t l1 = 1;
    int32_t v1 = -999;
    assert(c_inout_opt_int(b1, sizeof(b1), &l1, true, 77, &v1) == 1);
    assert(l1 == 3 && v1 == 77);

    /* Int?: 2 = ok & null (out_val untouched) */
    uint8_t b2[16] = "a";
    size_t l2 = 1;
    int32_t v2 = -123;
    assert(c_inout_opt_int(b2, sizeof(b2), &l2, false, 99, &v2) == 2);
    assert(l2 == 3 && memcmp(b2, "a:i", 3) == 0 && v2 == -123);

    /* Int?: 3 = overflow & null (out_val untouched) */
    uint8_t b3[1] = { 'a' };
    size_t l3 = 1;
    int32_t v3 = -456;
    assert(c_inout_opt_int(b3, sizeof(b3), &l3, false, 99, &v3) == 3);
    assert(l3 == 3 && v3 == -456);

    /* Boolean?: 0 / 2 */
    uint8_t bb0[16] = "x";
    size_t lb0 = 1;
    bool fb0 = false;
    assert(c_inout_opt_bool(bb0, sizeof(bb0), &lb0, true, true, &fb0) == 0);
    assert(lb0 == 3 && memcmp(bb0, "x:b", 3) == 0 && fb0 == true);
    uint8_t fb0_raw = 99;
    memcpy(&fb0_raw, &fb0, 1);
    assert(fb0_raw == 1);

    uint8_t bb2[16] = "x";
    size_t lb2 = 1;
    bool fb2 = true;
    assert(c_inout_opt_bool(bb2, sizeof(bb2), &lb2, false, false, &fb2) == 2);
    assert(lb2 == 3 && fb2 == true);

    /* POD?: 0 / 1 / 2 / 3 */
    uint8_t bp0[16] = "p";
    size_t lp0 = 1;
    FlaggedVal pv0 = { -1, false };
    assert(c_inout_opt_pod(bp0, sizeof(bp0), &lp0, true, 123, true, &pv0) == 0);
    assert(lp0 == 3 && memcmp(bp0, "p:p", 3) == 0 && pv0.num == 123 && pv0.ok == true);

    uint8_t bp1[1] = { 'p' };
    size_t lp1 = 1;
    FlaggedVal pv1 = { -1, false };
    assert(c_inout_opt_pod(bp1, sizeof(bp1), &lp1, true, 456, false, &pv1) == 1);
    assert(lp1 == 3 && pv1.num == 456 && pv1.ok == false);

    uint8_t bp2[16] = "p";
    size_t lp2 = 1;
    FlaggedVal pv2 = { 888, true };
    assert(c_inout_opt_pod(bp2, sizeof(bp2), &lp2, false, 1, false, &pv2) == 2);
    assert(lp2 == 3 && pv2.num == 888 && pv2.ok == true);

    uint8_t bp3[1] = { 'p' };
    size_t lp3 = 1;
    FlaggedVal pv3 = { 999, true };
    assert(c_inout_opt_pod(bp3, sizeof(bp3), &lp3, false, 1, false, &pv3) == 3);
    assert(lp3 == 3 && pv3.num == 999 && pv3.ok == true);

    printf("c11_v07_io_null ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_nullable_scalar_and_pod() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v07_io_null.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_null",
        "--out-dir",
        dist_str,
        "--export",
        "inoutOptInt:c_inout_opt_int",
        "--export",
        "inoutOptBool:c_inout_opt_bool",
        "--export",
        "inoutOptPod:c_inout_opt_pod",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v07_io_null.h")).expect("read header");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_inout_opt_int(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, bool arg1, int32_t arg2, int32_t *out_val);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_inout_opt_pod(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, bool arg1, int32_t arg2, bool arg3, FlaggedVal *out_val);"
        ),
        "{header}"
    );
    assert!(
        header.contains("returns 0=ok/1=buffer_too_small/2=null/3=buffer_too_small+null (writes non-null out_val on 0/1; untouched on 2/3)"),
        "{header}"
    );

    #[cfg(target_os = "macos")]
    {
        let dylib = dist.join("libv07_io_null.dylib");
        let nm = Command::new("nm")
            .args(["-gU"])
            .arg(&dylib)
            .output()
            .expect("run nm");
        assert!(nm.status.success(), "nm failed");
        let mut syms: Vec<&str> = std::str::from_utf8(&nm.stdout)
            .expect("utf8")
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .map(|s| s.strip_prefix('_').unwrap_or(s))
            .collect();
        syms.sort_unstable();
        assert_eq!(
            syms,
            vec!["c_inout_opt_bool", "c_inout_opt_int", "c_inout_opt_pod"]
        );
    }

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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_io_null")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run C11 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "c11_v07_io_null ok"
    );
}
