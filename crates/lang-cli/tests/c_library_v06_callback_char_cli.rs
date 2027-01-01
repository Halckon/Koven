//! End-to-end C11 CLI test for C ABI v0.6 `Char` Unicode validation in callbacks:
//! - Valid scalar `Char` (including 4-byte emoji U+1F600) round-trip
//! - `List<Char>` slice view parameter
//! - Invalid surrogate U+D800 returned from callback triggers runtime abort (`SIGABRT`)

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
            "koven-c-lib-v06-cb-char-{prefix}-{}-{nanos}-{id}",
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
fun mapChar(c: Char, cb: (Char) -> Char): Char {
    return cb(c)
}

fun countChars(cs: List<Char>, cb: (List<Char>) -> Int): Int {
    return cb(cs)
}
"#;

const C11_HOST: &str = r#"
#include "v06_cb_char.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static uint32_t echo_plus_one(uint32_t ch, void *ud) {
    (void)ud;
    return ch + 1;
}

static uint32_t bad_surrogate(uint32_t ch, void *ud) {
    (void)ch;
    (void)ud;
    return 0xD800u;
}

static int32_t count_cb(const uint32_t *ptr, size_t len, void *ud) {
    (void)ptr;
    (void)ud;
    return (int32_t)len;
}

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "bad-ret") == 0) {
        (void)c_map_char(0x41u, bad_surrogate, NULL);
        return 0;
    }
    uint32_t got = c_map_char(0x1F600u, echo_plus_one, NULL);
    if (got != 0x1F601u) {
        fprintf(stderr, "got=0x%x\n", got);
        return 1;
    }
    uint32_t cs[2] = { 0x41u, 0x1F600u };
    if (c_count_chars(cs, 2, count_cb, NULL) != 2) {
        return 2;
    }
    printf("v06_callback_char ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_callback_char_and_aborts_on_invalid_surrogate_return() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("cb_char.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v06_cb_char",
        "--out-dir",
        dist_str,
        "--export",
        "mapChar:c_map_char",
        "--export",
        "countChars:c_count_chars",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let header = fs::read_to_string(dist.join("v06_cb_char.h")).expect("read header");
    assert!(header.contains("Unicode"), "{header}");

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
        .arg(dist.join("libv06_cb_char.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let ok_run = Command::new(&exe).output().expect("run host ok");
    assert_eq!(ok_run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&ok_run.stdout).trim(),
        "v06_callback_char ok"
    );

    let bad_run = Command::new(&exe)
        .arg("bad-ret")
        .output()
        .expect("run host bad-ret");
    assert!(
        !bad_run.status.success(),
        "expected abort on surrogate callback return"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            bad_run.status.signal(),
            Some(6),
            "expected SIGABRT (6), got {:?}",
            bad_run.status
        );
    }
}
