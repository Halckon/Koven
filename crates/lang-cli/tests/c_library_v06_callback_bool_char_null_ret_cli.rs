//! End-to-end C11 CLI test for C ABI v0.6 callback return edge cases:
//! - Nullable `Boolean?` callback return with raw even non-zero byte `0x2A` normalized to `true`
//! - Nullable `Char?` callback return (valid 4-byte emoji `0x1F600`, `null`, and invalid `0xD800` -> SIGABRT)
//! - Callback taking borrowed `OpaqueHandle` and returning 2-stage UTF-8 `String`

use std::{
    fs,
    os::unix::process::ExitStatusExt,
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
            "koven-c-lib-v06-cb-bc-null-{prefix}-{}-{nanos}-{id}",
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
class Tag(val code: Int)

fun makeTag(code: Int): Tag {
    return Tag(code)
}

fun checkBoolOpt(mode: Int, cb: (Int) -> Boolean?): Int {
    val res = cb(mode)
    if (res == null) {
        return -1
    } else if (res == true) {
        return 1
    } else {
        return 0
    }
}

fun checkCharOpt(mode: Int, cb: (Int) -> Char?): UInt {
    val res = cb(mode)
    if (res == null) {
        return 0u
    }
    return res.code.toUInt()
}

fun describeTag(tag: Tag, cb: (Tag) -> String): String {
    return cb(tag)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_bc_null.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static bool opt_bool_cb(int32_t mode, bool *out_val, void *ud) {
    (void)ud;
    if (mode == 0) {
        return false; // null
    }
    uint8_t raw = (mode == 1) ? 0x2A : 0x00; // even non-zero byte -> must normalize to true
    memcpy(out_val, &raw, 1);
    return true;
}

static bool opt_char_cb(int32_t mode, uint32_t *out_val, void *ud) {
    (void)ud;
    if (mode == 0) {
        return false; // null
    }
    if (mode == 1) {
        *out_val = 0x1F600u; // valid 4-byte emoji
        return true;
    }
    *out_val = 0xD800u; // invalid surrogate -> SIGABRT
    return true;
}

static int32_t tag_to_str_cb(
    const Koven_Tag *tag,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    (void)tag;
    const char *msg = (const char *)ud;
    size_t len = strlen(msg);
    *out_len = len;
    if (out_cap < len) {
        return 1;
    }
    if (len > 0) {
        memcpy(out_ptr, msg, len);
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "bad_char_opt") == 0) {
        return (int)c_check_char_opt(2, opt_char_cb, NULL);
    }

    if (c_check_bool_opt(0, opt_bool_cb, NULL) != -1) return 1;
    if (c_check_bool_opt(1, opt_bool_cb, NULL) != 1) return 2;
    if (c_check_bool_opt(2, opt_bool_cb, NULL) != 0) return 3;

    if (c_check_char_opt(0, opt_char_cb, NULL) != 0u) return 4;
    if (c_check_char_opt(1, opt_char_cb, NULL) != 0x1F600u) return 5;

    Koven_Tag *tag = c_make_tag(7);
    if (!tag) return 6;
    uint8_t buf[32];
    size_t out_len = 0;
    const char *label = "tag-ok";
    int32_t st = c_describe_tag(tag, tag_to_str_cb, (void *)label, buf, sizeof(buf), &out_len);
    Tag_free(tag);
    Tag_free(NULL);
    if (st != 0 || out_len != strlen(label) || memcmp(buf, label, out_len) != 0) {
        return 7;
    }

    printf("v06_callback_bool_char_null_ret ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_bool_char_nullable_ret_and_handle_string() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_bc_null.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_bc_null",
        "--out-dir",
        dist_str,
        "--export",
        "makeTag:c_make_tag",
        "--export",
        "checkBoolOpt:c_check_bool_opt",
        "--export",
        "checkCharOpt:c_check_char_opt",
        "--export",
        "describeTag:c_describe_tag",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_bc_null.h")).expect("read header");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains("bool (*arg1_fn)(int32_t, bool *out_val, void *user_data)"),
        "{header}"
    );
    assert!(
        header.contains("bool (*arg1_fn)(int32_t, uint32_t *out_val, void *user_data)"),
        "{header}"
    );
    assert!(
        header.contains("int32_t (*arg1_fn)(const Koven_Tag *, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data)"),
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
        .arg(dist.join("libv06_cb_bc_null.a"))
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
        "v06_callback_bool_char_null_ret ok"
    );

    let abort_run = Command::new(&exe)
        .arg("bad_char_opt")
        .output()
        .expect("run bad_char_opt");
    assert_eq!(abort_run.status.signal(), Some(6));
}
