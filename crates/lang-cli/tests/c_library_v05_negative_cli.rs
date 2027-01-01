//! End-to-end CLI negative-case matrix for C ABI v0.5.
//! Each case uses its own isolated minimal `.ko` source and asserts the exact
//! C ABI rejection reason so unrelated parse or type-check errors cannot mask regressions.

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
            "koven-c-lib-v05-neg-{prefix}-{}-{nanos}-{id}",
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

fn assert_rejected(case_name: &str, src: &str, exports: &[&str], expected_reason: &str) {
    let dir = TempDir::create(case_name);
    let source = dir.path().join(format!("{case_name}.ko"));
    let dist = dir.path().join("dist");
    fs::write(&source, src).expect("write source");

    let mut args = vec![
        "build",
        source.to_str().unwrap(),
        "--lib-kind",
        "static",
        "--lib-name",
        case_name,
        "--out-dir",
        dist.to_str().unwrap(),
    ];
    for sym in exports {
        args.push("--export");
        args.push(sym);
    }

    let out = run_kovenc(&args);
    assert_ne!(
        out.status.code(),
        Some(0),
        "[{case_name}] expected rejection, but build succeeded"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(expected_reason),
        "[{case_name}] expected stderr containing `{expected_reason}`, got:\n{stderr}"
    );
}

#[test]
fn v05_inout_string_unsupported_return_shapes_are_rejected() {
    assert_rejected(
        "inout_str_ret_str",
        r#"
fun bad(inout s: String): String {
    s = "updated"
    return "ok"
}
"#,
        &["bad"],
        "inout String parameters are only supported on Unit-, scalar-, or POD-struct-returning functions",
    );

    assert_rejected(
        "inout_str_ret_handle",
        r#"
class Item(var x: Int)

fun bad(inout s: String): Item {
    return Item(s.length)
}
"#,
        &["bad"],
        "inout String parameters are only supported on Unit-, scalar-, or POD-struct-returning functions",
    );

    assert_rejected(
        "inout_str_ret_nullable",
        r#"
fun bad(inout s: String): Int? {
    return s.length
}
"#,
        &["bad"],
        "inout String parameters are only supported on Unit-, scalar-, or POD-struct-returning functions",
    );
}

#[test]
fn v05_opaque_handle_and_pod_collision_exclusions_are_rejected() {
    assert_rejected(
        "generic_class_handle",
        r#"
class Holder<T>(var value: T)

fun bad(h: Holder<Int>): Int {
    return h.value
}
"#,
        &["bad"],
        "generic classes are excluded from C ABI opaque handles",
    );

    assert_rejected(
        "handle_pod_typedef_collision",
        r#"
class Item(var x: Int)
value class Koven_Item(val y: Int)

fun makeItem(x: Int): Item {
    return Item(x)
}

fun readPod(p: Koven_Item): Int {
    return p.y
}
"#,
        &["makeItem", "readPod"],
        "Koven_Item",
    );
}

#[test]
fn v05_callback_exclusions_are_rejected() {
    assert_rejected(
        "cb_string_param",
        r#"
fun bad(cb: (String) -> Int): Int {
    return cb("hi")
}
"#,
        &["bad"],
        "callback parameters currently support fixed-width integers, Boolean, Char, Float, and Double",
    );

    assert_rejected(
        "cb_string_return",
        r#"
fun bad(cb: (Int) -> String): Int {
    return cb(1).length
}
"#,
        &["bad"],
        "callback return type currently supports Unit, fixed-width integers, Boolean, Char, Float, and Double",
    );

    // `inout` callable parameters are rejected earlier by frontend lowering before C ABI classification.
    assert_rejected(
        "cb_inout_param",
        r#"
fun bad(x: Int, inout cb: (Int) -> Int): Int {
    return cb(x)
}
"#,
        &["bad"],
        "UnsupportedNode",
    );

    assert_rejected(
        "cb_pod_param",
        r#"
value class Pair(val x: Int, val y: Int)

fun bad(cb: (Pair) -> Int): Int {
    return cb(Pair(1, 2))
}
"#,
        &["bad"],
        "callback parameters currently support fixed-width integers, Boolean, Char, Float, and Double",
    );

    assert_rejected(
        "handle_free_symbol_collision",
        r#"
class Item(var x: Int)

fun makeItem(x: Int): Item {
    return Item(x)
}

fun Item_free(x: Int): Int {
    return x
}
"#,
        &["makeItem", "Item_free"],
        "Item_free",
    );
}
