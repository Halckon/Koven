//! End-to-end C ABI v0.7 tests for atomic failure preservation and leading-dash `--out-dir`:
//! - A failed rebuild (frontend error under `--message-format=json`, exit code 1) leaves
//!   previously committed `.a`, `.h`, and `.pc` artifacts byte-for-byte untouched
//! - A relative leading-dash `--out-dir -out` is normalized to `./-out` in `link:` output
//!   and executes verbatim via `/bin/sh -c`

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
            "koven-c-lib-v07-atomic-{prefix}-{}-{nanos}-{id}",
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

fn run_kovenc(args: &[&str], cwd: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kovenc"));
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.output().expect("spawn kovenc")
}

#[test]
fn cli_v07_failed_rebuild_preserves_existing_artifacts_and_emits_json_diagnostics() {
    let dir = TempDir::create("preserve");
    let ko = dir.path().join("lib.ko");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    fs::write(&ko, "fun answer(): Int { return 42 }\n").expect("write v1 source");
    let ok = run_kovenc(
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "preserve_demo",
            "--emit-pkg-config",
            "--out-dir",
            dist_str,
            "--export",
            "answer:c_answer",
        ],
        None,
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "initial build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let orig_header = fs::read(dist.join("preserve_demo.h")).expect("read v1 header");
    let orig_archive = fs::read(dist.join("libpreserve_demo.a")).expect("read v1 archive");
    let orig_pc = fs::read(dist.join("preserve_demo.pc")).expect("read v1 pc");

    // Introduce a type error and rebuild with global `--message-format=json` before `build`.
    fs::write(&ko, "fun answer(): Int { return \"not an int\" }\n").expect("write broken v2");
    let fail = run_kovenc(
        &[
            "--message-format=json",
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "preserve_demo",
            "--emit-pkg-config",
            "--out-dir",
            dist_str,
            "--export",
            "answer:c_answer",
        ],
        None,
    );
    assert_eq!(
        fail.status.code(),
        Some(1),
        "expected exit code 1 for frontend diagnostic\nstderr: {}",
        String::from_utf8_lossy(&fail.stderr)
    );
    let stderr = String::from_utf8_lossy(&fail.stderr);
    let has_json = stderr
        .lines()
        .any(|line| line.trim_start().starts_with('{') && line.contains("\"severity\""));
    assert!(
        has_json,
        "expected JSON Lines diagnostic on stderr:\nstderr: {stderr}"
    );

    assert_eq!(
        fs::read(dist.join("preserve_demo.h")).expect("read preserved header"),
        orig_header
    );
    assert_eq!(
        fs::read(dist.join("libpreserve_demo.a")).expect("read preserved archive"),
        orig_archive
    );
    assert_eq!(
        fs::read(dist.join("preserve_demo.pc")).expect("read preserved pc"),
        orig_pc
    );
}

#[test]
fn cli_v07_leading_dash_relative_out_dir_normalizes_link_command() {
    let dir = TempDir::create("dash");
    fs::write(
        dir.path().join("dash.ko"),
        "fun inc(x: Int): Int { return x + 1 }\n",
    )
    .expect("write source");

    let out = run_kovenc(
        &[
            "build",
            "dash.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "dash_demo",
            "--out-dir",
            "-out",
            "--export",
            "inc:c_inc",
        ],
        Some(dir.path()),
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "build into -out failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let link_cmd = stdout
        .lines()
        .find_map(|line| line.strip_prefix("link: "))
        .expect("stdout must contain `link: ` line");
    assert!(
        link_cmd.contains("./-out"),
        "expected ./-out normalization in link command:\n{link_cmd}"
    );

    fs::write(
        dir.path().join("client.c"),
        r#"
#include "dash_demo.h"
#include <stdio.h>
int main(void) {
    if (c_inc(41) != 42) return 1;
    printf("v07_dash_out ok\n");
    return 0;
}
"#,
    )
    .expect("write client.c");

    let sh = Command::new("/bin/sh")
        .args(["-c", link_cmd])
        .current_dir(dir.path())
        .output()
        .expect("execute normalized link command");
    assert!(
        sh.status.success(),
        "link command failed:\n{link_cmd}\nstderr:\n{}",
        String::from_utf8_lossy(&sh.stderr)
    );

    let run = Command::new(dir.path().join("client"))
        .output()
        .expect("run client");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v07_dash_out ok"
    );
}
