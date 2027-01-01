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
    let ko = dir.path().join("par.ko");
    fs::write(&ko, "fun square(x: Int): Int { return x * x }\n").expect("write source");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap().to_owned();
    let dist_str = dist.to_str().unwrap().to_owned();

    let handles: Vec<_> = (0..4)
        .map(|_| {
            let ko_arg = ko_str.clone();
            let dist_arg = dist_str.clone();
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
                        "square:c_square",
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
    assert!(hdr.contains("KOVEN_API int32_t c_square(int32_t arg0);"));
    assert!(dist.join("libconcur_demo.a").exists());
    assert!(dist.join("concur_demo.pc").exists());

    // No leftover `.koven-stage-*` directories after all commits complete.
    for entry in fs::read_dir(&dist).expect("read dist dir") {
        let name = entry.expect("dir entry").file_name();
        let name = name.to_string_lossy();
        assert!(
            !name.starts_with(".koven-stage-"),
            "leftover staging directory found: {name}"
        );
    }

    let host_c = dir.path().join("host.c");
    fs::write(
        &host_c,
        r#"
#include "concur_demo.h"
#include <stdio.h>
int main(void) {
    if (c_square(7) != 49) return 1;
    printf("v07_concurrent_pack ok\n");
    return 0;
}
"#,
    )
    .expect("write host.c");

    let exe = dir.path().join("host");
    let cc = Command::new("cc")
        .args(["-std=c11", "-O0", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&dist)
        .arg(&host_c)
        .arg(dist.join("libconcur_demo.a"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v07_concurrent_pack ok"
    );
}
