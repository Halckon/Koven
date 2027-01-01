//! End-to-end C ABI v0.7 test exercising concurrent `kovenc build` invocations targeting
//! the same `--out-dir`, `--lib-name`, header, and `.pc` file to stress `DirCommitLock`
//! (`flock`) and isolated per-process staging directories.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    thread,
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
            "koven-c-lib-v07-concur-pack-{prefix}-{}-{nanos}-{id}",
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

#[test]
fn cli_v07_concurrent_builds_into_same_out_dir_stay_consistent() {
    let dir = TempDir::create("same-out");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap().to_owned();

    let handles: Vec<_> = (1..=4)
        .map(|ver| {
            let ko = dir.path().join(format!("par_v{ver}.ko"));
            fs::write(&ko, format!("fun ver(): Int {{ return {ver} }}\n")).expect("write source");
            let ko_arg = ko.to_str().unwrap().to_owned();
            let dist_arg = dist_str.clone();
            let export = format!("ver:c_ver_{ver}");
            thread::spawn(move || {
                Command::new(env!("CARGO_BIN_EXE_kovenc"))
                    .args([
                        "build",
                        &ko_arg,
                        "--lib-kind",
                        "static",
                        "--lib-name",
                        "concur_demo",
                        "--emit-pkg-config",
                        "--out-dir",
                        &dist_arg,
                        "--export",
                        &export,
                    ])
                    .output()
                    .expect("spawn kovenc")
            })
        })
        .collect();

    for handle in handles {
        let out = handle.join().expect("join build thread");
        assert_eq!(
            out.status.code(),
            Some(0),
            "concurrent build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let hdr = fs::read_to_string(dist.join("concur_demo.h")).expect("read header");
    let archive = dist.join("libconcur_demo.a");
    let pc = fs::read_to_string(dist.join("concur_demo.pc")).expect("read pc");
    assert!(archive.exists());
    assert!(pc.contains("Libs: ${libdir}/libconcur_demo.a"), "{pc}");

    // Header must declare exactly one completed transaction's export symbol.
    let matched: Vec<i32> = (1..=4)
        .filter(|ver| hdr.contains(&format!("KOVEN_API int32_t c_ver_{ver}(void);")))
        .collect();
    assert_eq!(
        matched.len(),
        1,
        "header must match exactly one transaction version, got {matched:?}:\n{hdr}"
    );
    let winning_ver = matched[0];

    // No leftover `.koven-stage-*` directories after all commits complete.
    for entry in fs::read_dir(&dist).expect("read dist dir") {
        let name = entry.expect("dir entry").file_name();
        let name = name.to_string_lossy();
        assert!(
            !name.starts_with(".koven-stage-"),
            "leftover staging directory found: {name}"
        );
    }

    // Archive must come from the exact same winning transaction as the header.
    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        format!(
            r#"
#include "concur_demo.h"
#include <stdio.h>
int main(void) {{
    if (c_ver_{winning_ver}() != {winning_ver}) return 1;
    printf("v07_concurrent_pack ok\n");
    return 0;
}}
"#
        ),
    )
    .expect("write host.c");

    let exe = dir.path().join("host");
    let cc = Command::new("cc")
        .args(["-std=c11", "-O0", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&dist)
        .arg(&host_c)
        .arg(&archive)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile host");
    assert!(
        cc.status.success(),
        "C11 link failed (header/archive version mismatch?):\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v07_concurrent_pack ok"
    );
}
