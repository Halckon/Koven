//! End-to-end v0.7 shared-library test for `String?` return + `String?` callback
//! whitelist hygiene (`nm`) and compile-time rejection of `inout String` -> `String?`.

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
            "koven-c-lib-v07-optstr-sh-{prefix}-{}-{nanos}-{id}",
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
fun resolveOpt(code: Int, f: (Int) -> String?): String? {
    return f(code)
}

fun badInoutOpt(inout s: String): String? {
    s = s + "!"
    return null
}
"#;

#[test]
fn cli_v07_nullable_string_shared_whitelist_and_inout_rejection() {
    let dir = TempDir::create("shared");
    let ko = dir.path().join("optstr_sh.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_optstr_sh",
        "--out-dir",
        dist_str,
        "--export",
        "resolveOpt:c_resolve_opt",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    #[cfg(target_os = "macos")]
    {
        let dylib = dist.join("libv07_optstr_sh.dylib");
        let nm = Command::new("nm")
            .args(["-gU"])
            .arg(&dylib)
            .output()
            .expect("run nm");
        assert!(nm.status.success(), "nm failed");
        let syms: Vec<&str> = std::str::from_utf8(&nm.stdout)
            .expect("utf8")
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .map(|s| s.strip_prefix('_').unwrap_or(s))
            .collect();
        assert_eq!(syms, vec!["c_resolve_opt"]);
    }

    let neg = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        "v07_optstr_bad",
        "--out-dir",
        dist.join("bad").to_str().unwrap(),
        "--export",
        "badInoutOpt:c_bad_inout_opt",
    ]);
    assert_ne!(
        neg.status.code(),
        Some(0),
        "inout String -> String? must be rejected"
    );
    let stderr = String::from_utf8_lossy(&neg.stderr);
    assert!(
        stderr.contains("inout String parameters are only supported"),
        "unexpected stderr:\n{stderr}"
    );
}
