//! End-to-end C ABI v0.7 tests for `pkg-config` `.pc` emission and C consumer
//! linking when `--out-dir` contains spaces and commas.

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
            "koven-c-lib-v07-pc-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_pkg_config_static_and_shared_in_space_comma_dir() {
    let dir = TempDir::create("space-comma");
    let src = dir.path().join("math.ko");
    fs::write(&src, "fun addOne(x: Int): Int { return x + 1 }\n").expect("write math.ko");

    let out_dir = dir.path().join("out space,dir");
    let out_str = out_dir.to_str().unwrap();

    // 1. Static archive with --emit-pkg-config.
    let ok_static = run_kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "mstatic",
        "--header-name",
        "mstatic.h",
        "--out-dir",
        out_str,
        "--emit-pkg-config",
        "--export",
        "addOne:c_add_one",
    ]);
    assert_eq!(
        ok_static.status.code(),
        Some(0),
        "static build failed:\n{}",
        String::from_utf8_lossy(&ok_static.stderr)
    );
    let static_pc = fs::read_to_string(out_dir.join("mstatic.pc")).expect("read static pc");
    assert!(
        static_pc.contains(r"out\ space,dir"),
        "expected escaped space in static .pc prefix:\n{static_pc}"
    );
    assert!(
        static_pc.contains("Libs: ${libdir}/libmstatic.a\n"),
        "unexpected static Libs line:\n{static_pc}"
    );

    // 2. Shared library with --emit-pkg-config in the same space+comma directory.
    let ok_shared = run_kovenc(&[
        "build",
        src.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "mshared",
        "--header-name",
        "mshared.h",
        "--out-dir",
        out_str,
        "--emit-pkg-config",
        "--export",
        "addOne:c_add_one",
    ]);
    assert_eq!(
        ok_shared.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&ok_shared.stderr)
    );
    let shared_pc = fs::read_to_string(out_dir.join("mshared.pc")).expect("read shared pc");
    assert!(
        shared_pc.contains(r"out\ space,dir"),
        "expected escaped space in shared .pc prefix:\n{shared_pc}"
    );
    assert!(
        shared_pc.contains("Libs: -L${libdir} -Xlinker -rpath -Xlinker ${libdir} -lmshared\n"),
        "expected -Xlinker -rpath form for comma out-dir:\n{shared_pc}"
    );

    // 3. Compile and run a C consumer against the shared library using -Xlinker -rpath.
    let client_c = dir.path().join("client.c");
    fs::write(
        &client_c,
        r#"#include "mshared.h"
#include <stdio.h>
int main(void) {
    printf("%lld\n", (long long)c_add_one(41));
    return 0;
}
"#,
    )
    .expect("write client.c");
    let bin = dir.path().join("client");
    let cc = Command::new("cc")
        .arg(format!("-I{out_str}"))
        .arg(&client_c)
        .arg(format!("-L{out_str}"))
        .arg("-Xlinker")
        .arg("-rpath")
        .arg("-Xlinker")
        .arg(out_str)
        .arg("-lmshared")
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("run cc");
    assert_eq!(
        cc.status.code(),
        Some(0),
        "cc failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = Command::new(&bin).output().expect("run client");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
}
