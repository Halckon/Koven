//! End-to-end C ABI v0.7 tests for CLI packaging validation and control-file isolation:
//! - Custom `--header-name exports.lst` / `exports.map` on shared libraries are not overwritten
//! - Standard header names (`stdint.h`, `stdbool.h`, `stddef.h`), leading-dash `--lib-name`,
//!   `.pc` collisions, and invalid boolean flag forms fail fast with exit code 2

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
            "koven-c-lib-v07-cli-val-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_isolates_shared_control_files_from_custom_header_names() {
    let dir = TempDir::create("control");
    let ko = dir.path().join("ctrl.ko");
    fs::write(&ko, "fun idInt(x: Int): Int { return x }\n").expect("write source");

    for header_name in ["exports.lst", "exports.map"] {
        let dist = dir.path().join(format!("dist-{header_name}"));
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            "shared",
            "--lib-name",
            "ctrl_demo",
            "--header-name",
            header_name,
            "--out-dir",
            dist.to_str().unwrap(),
            "--export",
            "idInt:c_id_int",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "shared build with --header-name {header_name} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let header = fs::read_to_string(dist.join(header_name)).expect("read custom header");
        assert!(
            header.contains("KOVEN_API int32_t c_id_int(int32_t arg0);"),
            "custom header {header_name} was overwritten or corrupted:\n{header}"
        );
    }
}

#[test]
fn cli_v07_rejects_invalid_lib_names_header_names_and_bool_flag_forms() {
    let dir = TempDir::create("reject");
    let ko = dir.path().join("demo.ko");
    fs::write(&ko, "fun ok(): Int { return 1 }\n").expect("write source");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "-bad",
            "--out-dir",
            dist_str,
            "--export",
            "ok:c_ok",
        ],
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--header-name",
            "STDINT.H",
            "--out-dir",
            dist_str,
            "--export",
            "ok:c_ok",
        ],
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--header-name",
            "demo.pc",
            "--emit-pkg-config",
            "--out-dir",
            dist_str,
            "--export",
            "ok:c_ok",
        ],
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--emit-pkg-config=true",
            "--out-dir",
            dist_str,
            "--export",
            "ok:c_ok",
        ],
        &[
            "build",
            ko_str,
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--emit-pkg-config",
            "--emit-pkg-config",
            "--out-dir",
            dist_str,
            "--export",
            "ok:c_ok",
        ],
    ];

    for args in cases {
        let out = run_kovenc(args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit code 2 for args {args:?}, got {:?}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !dist.exists(),
        "rejected CLI calls must fail before touching output dir"
    );
}
