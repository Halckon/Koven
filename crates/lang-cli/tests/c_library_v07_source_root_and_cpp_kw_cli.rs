//! End-to-end C ABI v0.7 tests for single-file `--source-root` exports and
//! pre-flight rejection of C++17 keywords and `<stdint.h>` reserved macros.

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
            "koven-c-lib-v07-cppkw-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_rejects_cpp_keywords_stdint_macros_and_supports_popen_reserved_check() {
    let dir = TempDir::create("reserved");
    let src = dir.path().join("api.ko");
    fs::write(&src, "fun compute(x: Int): Int { return x * 2 }\n").expect("write api.ko");
    let out_dir = dir.path().join("dist");

    for bad_alias in ["class", "namespace", "INT32_MAX", "popen", "main"] {
        let export_spec = format!("compute:{bad_alias}");
        let out = run_kovenc(&[
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "api",
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--export",
            &export_spec,
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "expected pre-flight rejection for alias `{bad_alias}`"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(bad_alias),
            "stderr should mention `{bad_alias}`:\n{stderr}"
        );
    }

    assert!(!out_dir.join("libapi.a").exists());
}

#[test]
fn cli_v07_source_root_validates_package_path_and_exports_function() {
    let dir = TempDir::create("srcroot");
    let src_root = dir.path().join("src");
    let entry_dir = src_root.join("entry");
    fs::create_dir_all(&entry_dir).expect("create entry dir");
    let entry = entry_dir.join("Entry.ko");
    fs::write(
        &entry,
        "package entry\nfun runTriple(x: Int): Int { return x * 3 }\n",
    )
    .expect("write Entry.ko");

    let out_dir = dir.path().join("dist");
    let ok = run_kovenc(&[
        "build",
        entry.to_str().unwrap(),
        "--source-root",
        src_root.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "srclab",
        "--header-name",
        "srclab.h",
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--export",
        "runTriple:c_run_triple",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "source-root build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let hdr = fs::read_to_string(out_dir.join("srclab.h")).expect("read header");
    assert!(hdr.contains("c_run_triple"), "missing export alias:\n{hdr}");
    assert!(out_dir.join("libsrclab.a").exists());
}
