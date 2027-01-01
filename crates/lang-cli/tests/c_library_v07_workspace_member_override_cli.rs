//! End-to-end C ABI v0.7 tests for workspace member `[c-library]` manifest
//! defaults, CLI override precedence, and dependency symbol hiding.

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
            "koven-c-lib-v07-ws-{prefix}-{}-{nanos}-{id}",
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

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write file");
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

#[test]
fn cli_v07_workspace_member_c_library_defaults_and_overrides() {
    let dir = TempDir::create("defaults");
    let ws_manifest = dir.path().join("project.toml");
    write_file(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"core\", \"app\"]\n",
    );
    write_file(
        &dir.path().join("core/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"core\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &dir.path().join("core/src/core/Ops.ko"),
        "package core\n\npublic fun doubleVal(x: Int): Int {\n    return x * 2\n}\n",
    );
    write_file(
        &dir.path().join("app/project.toml"),
        r#"schema = "koven.project"
version = 1

[project]
language-version = "1"
name = "app"
source-roots = ["src"]

[dependencies]
core = { path = "../core" }

[c-library]
kind = "static"
name = "wsapp"
header-name = "wsapp.h"
out-dir = "dist_ws"
pkg-config = true
exports = ["app.runDouble:ws_run_double"]
"#,
    );
    write_file(
        &dir.path().join("app/src/app/Api.ko"),
        "package app\n\nimport core.doubleVal\n\nfun runDouble(x: Int): Int {\n    return doubleVal(x) + 1\n}\n",
    );

    // 1. Build using workspace member's [c-library] defaults.
    let ok_default = run_kovenc(&[
        "build",
        "--workspace",
        ws_manifest.to_str().unwrap(),
        "--member",
        "app",
        "--c-library",
    ]);
    assert_eq!(
        ok_default.status.code(),
        Some(0),
        "workspace default build failed:\n{}",
        String::from_utf8_lossy(&ok_default.stderr)
    );
    let default_dist = dir.path().join("app/dist_ws");
    assert!(default_dist.join("libwsapp.a").is_file());
    assert!(default_dist.join("wsapp.pc").is_file());
    let default_hdr = fs::read_to_string(default_dist.join("wsapp.h")).expect("read wsapp.h");
    assert!(default_hdr.contains("ws_run_double"), "{default_hdr}");
    assert!(!default_hdr.contains("doubleVal"), "{default_hdr}");

    // 2. Override kind, name, header-name, and out-dir via CLI.
    let override_dist = dir.path().join("dist_override");
    let ok_override = run_kovenc(&[
        "build",
        "--workspace",
        ws_manifest.to_str().unwrap(),
        "--member",
        "app",
        "--c-library",
        "--lib-kind",
        "shared",
        "--lib-name",
        "wsapp_dyn",
        "--header-name",
        "wsapp_dyn.h",
        "--out-dir",
        override_dist.to_str().unwrap(),
    ]);
    assert_eq!(
        ok_override.status.code(),
        Some(0),
        "workspace override build failed:\n{}",
        String::from_utf8_lossy(&ok_override.stderr)
    );
    let shared_name = if cfg!(target_os = "macos") {
        "libwsapp_dyn.dylib"
    } else {
        "libwsapp_dyn.so"
    };
    assert!(override_dist.join(shared_name).is_file());
    assert!(override_dist.join("wsapp_dyn.h").is_file());
    assert!(override_dist.join("wsapp_dyn.pc").is_file());
}
