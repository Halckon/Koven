//! End-to-end CLI tests for C ABI v0.5 multi-alias exports, empty `inout String`
//! (`cap == 0, len == 0, ptr == NULL`), and multi-byte UTF-8 round-trips.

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
            "koven-c-lib-v05-alias-utf8-{prefix}-{}-{nanos}-{id}",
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

const ALIAS_UTF8_SRC: &str = r#"
class Tag(var id: Int)

fun makeTag(id: Int): Tag = Tag(id)

fun appendUtf8(inout s: String, t: Tag): Int {
    s = s + "-你好"
    return t.id
}
"#;

const C11_ALIAS_UTF8_HOST: &str = r#"
#include "v05_alias_utf8.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    Koven_Tag *t = c_make_tag(7);
    if (t == NULL) {
        return 1;
    }

    // Empty input (`ptr == NULL, cap == 0, len == 0`) via first alias returns status 1
    // with exact UTF-8 byte length of "-你好" (1 + 3 + 3 = 7 bytes).
    size_t len = 0;
    int32_t id = -1;
    int32_t rc = c_append_utf8_a(NULL, 0, &len, t, &id);
    if (rc != 1 || len != 7 || id != 7) {
        fprintf(stderr, "empty probe mismatch: rc=%d len=%zu id=%d\n", rc, len, id);
        Tag_free(t);
        return 2;
    }

    // Multi-byte UTF-8 input via second alias appends "-你好" cleanly.
    const char *seed = "🚀";
    uint8_t buf[32];
    size_t seed_len = strlen(seed);
    memcpy(buf, seed, seed_len);
    len = seed_len;
    id = -1;
    rc = c_append_utf8_b(buf, sizeof(buf), &len, t, &id);
    const char *expected = "🚀-你好";
    size_t expected_len = strlen(expected);
    if (rc != 0 || id != 7 || len != expected_len || memcmp(buf, expected, expected_len) != 0) {
        fprintf(stderr, "utf8 roundtrip mismatch: rc=%d len=%zu expected=%zu id=%d\n",
                rc, len, expected_len, id);
        Tag_free(t);
        return 3;
    }

    Tag_free(t);
    printf("c11_v05_alias_utf8 ok\n");
    return 0;
}
"#;

#[test]
fn cli_v05_multi_alias_empty_and_utf8_inout_string() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v05_alias_utf8.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, ALIAS_UTF8_SRC).expect("write source");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v05_alias_utf8",
            "--out-dir",
            dist_str,
            "--export",
            "makeTag:c_make_tag",
            "--export",
            "appendUtf8:c_append_utf8_a",
            "--export",
            "appendUtf8:c_append_utf8_b",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} alias/utf8 build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v05_alias_utf8.h")).expect("read header");
    assert!(header.contains("c_append_utf8_a("), "{header}");
    assert!(header.contains("c_append_utf8_b("), "{header}");

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_ALIAS_UTF8_HOST).expect("write host.c");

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
        .arg(dist.join("libv05_alias_utf8.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static");
    assert!(cc_static.status.success());
    let run_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout).trim(),
        "c11_v05_alias_utf8 ok"
    );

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
        .arg("-lv05_alias_utf8")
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
        "c11_v05_alias_utf8 ok"
    );
}
