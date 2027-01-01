//! End-to-end CLI test for workspace-member declarative `[c-library]` exporting C ABI v0.5
//! features (opaque resource handle, `inout String`, read-only callback, and `.pc` pkg-config).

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
            "koven-c-lib-v05-ws-{prefix}-{}-{nanos}-{id}",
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

const WS_TOML: &str = r#"schema = "koven.project"
version = 1

[workspace]
members = ["ffi"]
"#;

const MEMBER_TOML: &str = r#"schema = "koven.project"
version = 1

[project]
name = "ffi"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "ws_v05"
header-name = "ws_v05_api.h"
out-dir = "dist"
pkg-config = true
exports = [
    "api.openSession:ws_open_session",
    "api.runCallback:ws_run_cb",
    "api.tagSession:ws_tag_session",
]
"#;

const MEMBER_SRC: &str = r#"package api

class Session(var id: Int)

fun openSession(id: Int): Session = Session(id)

fun runCallback(s: Session, cb: (Int) -> Int): Int = cb(s.id)

fun tagSession(inout label: String, s: Session): Int {
    label = label + ":ws"
    return s.id
}
"#;

const C11_WS_HOST: &str = r#"
#include "ws_v05_api.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t add_offset(int32_t x, void *ud) {
    return x + (*(const int32_t *)ud);
}

int main(void) {
    Session_free(NULL);
    Koven_Session *s = ws_open_session(40);
    if (s == NULL) {
        return 1;
    }
    int32_t off = 2;
    if (ws_run_cb(s, add_offset, &off) != 42) {
        Session_free(s);
        return 2;
    }
    uint8_t buf[16] = "job";
    size_t len = 3;
    int32_t id = -1;
    if (ws_tag_session(buf, sizeof(buf), &len, s, &id) != 0) {
        Session_free(s);
        return 3;
    }
    if (id != 40 || len != 6 || memcmp(buf, "job:ws", 6) != 0) {
        Session_free(s);
        return 4;
    }
    Session_free(s);
    printf("c11_v05_ws ok\n");
    return 0;
}
"#;

#[test]
fn workspace_member_declarative_v05_c_library_builds_and_links() {
    let tmp = TempDir::create("demo");
    let ws_manifest = tmp.path().join("project.toml");
    let member_dir = tmp.path().join("ffi");
    fs::create_dir_all(member_dir.join("src/api")).expect("create member src");

    fs::write(&ws_manifest, WS_TOML).expect("write ws project.toml");
    fs::write(member_dir.join("project.toml"), MEMBER_TOML).expect("write member project.toml");
    fs::write(member_dir.join("src/api/session.ko"), MEMBER_SRC).expect("write session.ko");

    let out = run_kovenc(&[
        "build",
        "--workspace",
        ws_manifest.to_str().unwrap(),
        "--member",
        "ffi",
        "--c-library",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "workspace v0.5 declarative build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let dist = member_dir.join("dist");
    let archive = dist.join("libws_v05.a");
    let header = dist.join("ws_v05_api.h");
    let pc = dist.join("ws_v05.pc");
    assert!(archive.is_file());
    assert!(header.is_file());
    assert!(pc.is_file());

    let pc_text = fs::read_to_string(&pc).expect("read .pc");
    assert!(pc_text.contains("Name: ws_v05\n"), "{pc_text}");
    assert!(pc_text.contains("libws_v05.a"), "{pc_text}");

    let host_c = tmp.path().join("host.c");
    fs::write(&host_c, C11_WS_HOST).expect("write host.c");

    let exe = tmp.path().join("c_ws");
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
            dist.to_str().unwrap(),
        ])
        .arg(&host_c)
        .arg(&archive)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 ws host");
    assert!(
        cc.status.success(),
        "C11 ws compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run C11 ws host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "c11_v05_ws ok");
}
