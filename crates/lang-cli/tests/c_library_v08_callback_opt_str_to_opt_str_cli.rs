//! End-to-end v0.8 cross-feature test for `(String?) -> String?` callbacks
//! covering status codes `0` (present & fits), `1` (present & grow/retry), `2` (null),
//! UTF-8 payloads, `NULL+0+true`, `present=false`, and invalid UTF-8 abort.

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
            "koven-c-lib-v08-cb-opt-s2s-{prefix}-{}-{nanos}-{id}",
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

fn assert_aborted_with(output: &Output, label: &str, expected_stderr: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(6),
            "expected SIGABRT for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(not(unix))]
    {
        assert!(
            !output.status.success(),
            "expected abort for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_stderr),
        "expected stderr containing {expected_stderr:?} for {label}, got:\n{stderr}"
    );
}

const SOURCE_KO: &str = r#"
fun mapOptStr(s: String?, cb: (String?) -> String?): String? {
    return cb(s)
}
"#;

const C11_HOST: &str = r#"
#include "v08_cb_opt_s2s.h"
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t echo_opt_cb(
    const uint8_t *in_ptr,
    size_t in_len,
    bool in_present,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *user_data
) {
    (void)user_data;
    if (!in_present) {
        return 2;
    }
    const char *prefix = "ok:";
    size_t plen = 3;
    size_t total = plen + in_len;
    *out_len = total;
    if (total > out_cap) {
        return 1;
    }
    memcpy(out_ptr, prefix, plen);
    if (in_len > 0) {
        memcpy(out_ptr + plen, in_ptr, in_len);
    }
    return 0;
}

static int32_t bad_utf8_cb(
    const uint8_t *in_ptr,
    size_t in_len,
    bool in_present,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *user_data
) {
    (void)in_ptr; (void)in_len; (void)in_present; (void)user_data;
    *out_len = 2;
    if (out_cap < 2) {
        return 1;
    }
    out_ptr[0] = 0xff;
    out_ptr[1] = 0xfe;
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "abort-bad-utf8") == 0) {
        uint8_t out[16];
        size_t out_len = 0;
        (void)c_map_opt_str(NULL, 0, false, bad_utf8_cb, NULL, out, sizeof(out), &out_len);
        return 0;
    }

    uint8_t out[64];
    size_t out_len = 0x1234;
    /* null -> null (status 2) */
    assert(c_map_opt_str(NULL, 0, false, echo_opt_cb, NULL, out, sizeof(out), &out_len) == 2);

    /* empty NULL+0+true -> "ok:" */
    assert(c_map_opt_str(NULL, 0, true, echo_opt_cb, NULL, out, sizeof(out), &out_len) == 0);
    assert(out_len == 3 && memcmp(out, "ok:", 3) == 0);

    /* multi-byte UTF-8 */
    const uint8_t msg[] = "你好";
    assert(c_map_opt_str(msg, 6, true, echo_opt_cb, NULL, out, sizeof(out), &out_len) == 0);
    assert(out_len == 9 && memcmp(out, "ok:你好", 9) == 0);

    /* output buffer too small -> status 1 with required length */
    uint8_t small[4];
    size_t small_len = 0;
    assert(c_map_opt_str(msg, 6, true, echo_opt_cb, NULL, small, sizeof(small), &small_len) == 1);
    assert(small_len == 9);

    printf("c11_v08_cb_opt_s2s ok\n");
    return 0;
}
"#;

#[test]
fn cli_v08_callback_opt_str_to_opt_str_round_trip() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v08_cb_opt_s2s.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_cb_opt_s2s",
        "--out-dir",
        dist_str,
        "--export",
        "mapOptStr:c_map_opt_str",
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
        .arg("-lv08_cb_opt_s2s")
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
        "c11_v08_cb_opt_s2s ok"
    );

    let abort_run = Command::new(&exe_c)
        .arg("abort-bad-utf8")
        .output()
        .expect("run abort probe");
    assert_aborted_with(
        &abort_run,
        "abort-bad-utf8",
        "invalid UTF-8 returned from C ABI String callback",
    );
}
