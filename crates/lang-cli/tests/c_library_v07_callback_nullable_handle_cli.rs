//! End-to-end v0.7 test for synchronous borrowed callbacks accepting nullable opaque handles (`T?`).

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
            "koven-c-lib-v07-cb-opt-handle-{prefix}-{}-{nanos}-{id}",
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
class Session(var id: Int)

fun makeSession(id: Int): Session = Session(id)

fun getSessionId(s: Session): Int = s.id

fun visitOptSession(s: Session?, cb: (Session?) -> Int): Int {
    return cb(s)
}
"#;

const C11_HOST: &str = r#"
#include "v07_cb_opt_handle.h"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>

static int32_t inspect_cb(const Koven_Session *s, void *user_data) {
    int32_t fallback = *(const int32_t *)user_data;
    if (s == NULL) {
        return fallback;
    }
    return c_get_session_id(s) + 100;
}

int main(void) {
    int32_t fallback = -7;
    assert(c_visit_opt_session(NULL, inspect_cb, &fallback) == -7);

    Koven_Session *s = c_make_session(23);
    assert(s != NULL);
    assert(c_visit_opt_session(s, inspect_cb, &fallback) == 123);
    Session_free(s);

    printf("c11_v07_cb_opt_handle ok\n");
    return 0;
}
"#;

#[test]
fn cli_v07_callback_nullable_opaque_handle() {
    let dir = TempDir::create("c11");
    let ko = dir.path().join("v07_cb_opt_handle.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_cb_opt_handle",
        "--out-dir",
        dist_str,
        "--export",
        "makeSession:c_make_session",
        "--export",
        "getSessionId:c_get_session_id",
        "--export",
        "visitOptSession:c_visit_opt_session",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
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
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_cb_opt_handle")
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
        "c11_v07_cb_opt_handle ok"
    );
}
