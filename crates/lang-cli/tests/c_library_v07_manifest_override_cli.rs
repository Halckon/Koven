//! End-to-end C ABI v0.7 tests for declarative `[c-library]` manifest builds,
//! CLI override precedence, and verbatim export declaration ordering in generated headers.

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
            "koven-c-lib-v07-manifest-{prefix}-{}-{nanos}-{id}",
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

#[test]
fn cli_v07_manifest_defaults_export_order_and_cli_overrides() {
    let dir = TempDir::create("override");
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).expect("create src dir");
    fs::write(
        src_dir.join("lib.ko"),
        "fun zFirst(x: Int): Int { return x + 1 }\nfun aSecond(x: Int): Int { return x + 2 }\n",
    )
    .expect("write lib.ko");

    let manifest = dir.path().join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1

[project]
name = "manifest_demo"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "static"
name = "m_default"
header-name = "m_default.h"
out-dir = "dist_default"
pkg-config = true
exports = ["zFirst:c_z_first", "aSecond:c_a_second"]
"#,
    )
    .expect("write project.toml");

    // 1. Build using manifest defaults only.
    let ok_default = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
    ]);
    assert_eq!(
        ok_default.status.code(),
        Some(0),
        "manifest default build failed:\n{}",
        String::from_utf8_lossy(&ok_default.stderr)
    );
    let default_dist = dir.path().join("dist_default");
    let default_hdr = fs::read_to_string(default_dist.join("m_default.h")).expect("read header");
    assert!(default_dist.join("libm_default.a").exists());
    assert!(default_dist.join("m_default.pc").exists());
    let pos_z = default_hdr.find("c_z_first").expect("c_z_first in header");
    let pos_a = default_hdr
        .find("c_a_second")
        .expect("c_a_second in header");
    assert!(
        pos_z < pos_a,
        "header must preserve declaration order:\n{default_hdr}"
    );

    // 2. Override name, header-name, and out-dir via explicit CLI flags.
    let override_dist = dir.path().join("dist_override");
    let ok_override = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
        "--lib-name",
        "m_override",
        "--header-name",
        "custom_api.h",
        "--out-dir",
        override_dist.to_str().unwrap(),
    ]);
    assert_eq!(
        ok_override.status.code(),
        Some(0),
        "manifest override build failed:\n{}",
        String::from_utf8_lossy(&ok_override.stderr)
    );
    assert!(override_dist.join("libm_override.a").exists());
    assert!(override_dist.join("custom_api.h").exists());
    assert!(override_dist.join("m_override.pc").exists());
}
