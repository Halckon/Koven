//! Isolated negative compile-time rejection tests for C ABI v0.6 boundaries.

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
            "koven-c-lib-v06-neg-{prefix}-{}-{nanos}-{id}",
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
fn cli_rejects_v06_unsupported_combinations() {
    let cases = [
        (
            "inout_str_nullable_ret",
            "fun bad(inout s: String): Int? { s = s + \"!\"; return 1 }\n",
            "bad",
            "inout String parameters are only supported on Unit-, scalar-, POD-struct-, opaque-handle-, or nullable-String-returning functions",
        ),
        (
            "inout_str_str_ret",
            "fun bad(inout s: String): String { s = s + \"!\"; return \"x\" }\n",
            "bad",
            "inout String parameters are only supported on Unit-, scalar-, POD-struct-, opaque-handle-, or nullable-String-returning functions",
        ),
        (
            "cb_inout_handle",
            "class Item(var n: Int)\nfun bad(cb: (inout Item) -> Int): Int { var x = Item(1); return cb(x) }\n",
            "bad",
            "argument marker does not match the parameter contract",
        ),
        (
            "cb_inout_pod",
            "value class Pt(val x: Int)\nfun bad(cb: (inout Pt) -> Int): Int { var p = Pt(1); return cb(p) }\n",
            "bad",
            "argument marker does not match the parameter contract",
        ),
        (
            "cb_non_pod_class_ret",
            "class Item(var n: Int)\nfun bad(cb: (Int) -> Item): Int { val x = cb(1); return x.n }\n",
            "bad",
            "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, Double, String, POD value classes, and nullable scalars/POD value classes",
        ),
        (
            "cb_nullable_string_ret",
            "fun bad(cb: (Int) -> String?): Int { val s = cb(1); return if (s == null) 0 else 1 }\n",
            "bad",
            "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, Double, String, POD value classes, and nullable scalars/POD value classes",
        ),
    ];

    let dir = TempDir::create("all");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    for (name, src, export, expected) in cases {
        let ko = dir.path().join(format!("{name}.ko"));
        fs::write(&ko, src).expect("write negative source");
        let out = run_kovenc(&[
            "build",
            ko.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            name,
            "--out-dir",
            dist_str,
            "--export",
            export,
        ]);
        assert_ne!(
            out.status.code(),
            Some(0),
            "case `{name}` should have failed"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected),
            "case `{name}` expected `{expected}`, got:\n{stderr}"
        );
    }
}
