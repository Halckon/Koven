//! End-to-end C ABI v0.7 test verifying shared library packaging, `pkg-config` emission,
//! and verbatim `/bin/sh -c` execution of the printed `link:` command when `--out-dir`
//! contains spaces, a comma, and a single quote.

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
            "koven-c-lib-v07-rpath-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_shared_library_link_command_works_with_spaces_comma_and_quote() {
    let dir = TempDir::create("special");
    let ko = dir.path().join("rpath_demo.ko");
    fs::write(&ko, "fun triple(x: Int): Int { return x * 3 }\n").expect("write source");

    let dist = dir.path().join("dist, 'v7'");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "rpath_demo",
        "--emit-pkg-config",
        "--out-dir",
        dist_str,
        "--export",
        "triple:c_triple",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let link_cmd = stdout
        .lines()
        .find_map(|line| line.strip_prefix("link: "))
        .expect("stdout must include `link: ` instruction");
    assert!(
        link_cmd.contains("-Xlinker -rpath -Xlinker"),
        "expected comma-safe rpath in link command:\n{link_cmd}"
    );

    let pc = fs::read_to_string(dist.join("rpath_demo.pc")).expect("read rpath_demo.pc");
    assert!(
        pc.contains("-Xlinker -rpath -Xlinker ${libdir} -lrpath_demo"),
        "unexpected .pc contents:\n{pc}"
    );

    // Execute the emitted `link:` command verbatim inside a scratch workdir via `/bin/sh -c`.
    let client_dir = dir.path().join("client");
    fs::create_dir_all(&client_dir).expect("create client dir");
    fs::write(
        client_dir.join("client.c"),
        r#"
#include "rpath_demo.h"
#include <stdio.h>
int main(void) {
    if (c_triple(14) != 42) return 1;
    printf("v07_shared_rpath ok\n");
    return 0;
}
"#,
    )
    .expect("write client.c");

    let sh = Command::new("/bin/sh")
        .args(["-c", link_cmd])
        .current_dir(&client_dir)
        .output()
        .expect("execute link command via /bin/sh");
    assert!(
        sh.status.success(),
        "emitted link command failed:\n{link_cmd}\nstderr:\n{}",
        String::from_utf8_lossy(&sh.stderr)
    );

    let run = Command::new(client_dir.join("client"))
        .output()
        .expect("run linked client");
    assert_eq!(
        run.status.code(),
        Some(0),
        "client failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v07_shared_rpath ok"
    );
}
