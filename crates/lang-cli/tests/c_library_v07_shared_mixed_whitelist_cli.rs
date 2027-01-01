//! End-to-end C ABI v0.7 test verifying shared library dynamic symbol hygiene
//! for a mixed export table (scalar, private helper hiding, `String` callback,
//! and opaque handle with generated `_free`).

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
            "koven-c-lib-v07-wl-{prefix}-{}-{nanos}-{id}",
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
class Boxed(val v: Int)

private fun hiddenHelper(x: Int): Int {
    return x * 10
}

fun makeBox(x: Int): Boxed {
    return Boxed(hiddenHelper(x))
}

fun readBox(b: Boxed): Int {
    return b.v
}

fun applyCb(x: Int, cb: (Int) -> String): Int {
    val s = cb(x)
    return s.length
}
"#;

#[test]
fn cli_v07_shared_library_mixed_exports_preserve_symbol_whitelist() {
    let dir = TempDir::create("mixed");
    let ko = dir.path().join("mixed.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_mixed",
        "--out-dir",
        dist_str,
        "--emit-pkg-config",
        "--export",
        "makeBox:c_make_box",
        "--export",
        "readBox:c_read_box",
        "--export",
        "applyCb:c_apply_cb",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let shared_path = dist.join(if cfg!(target_os = "macos") {
        "libv07_mixed.dylib"
    } else {
        "libv07_mixed.so"
    });
    assert!(shared_path.is_file());
    assert!(dist.join("v07_mixed.pc").is_file());

    let hdr = fs::read_to_string(dist.join("v07_mixed.h")).expect("read header");
    assert!(hdr.contains("2-stage UTF-8 out buffer"), "{hdr}");
    assert!(hdr.contains("returns owned handle; release with"), "{hdr}");
    assert!(!hdr.contains("hiddenHelper"), "{hdr}");

    let nm = Command::new("nm")
        .args(["-gU", shared_path.to_str().unwrap()])
        .output()
        .expect("run nm -gU");
    assert!(nm.status.success());
    let nm_text = String::from_utf8_lossy(&nm.stdout);
    let mut exported: Vec<String> = nm_text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let _addr = parts.next()?;
            let kind = parts.next()?;
            let sym = parts.next()?;
            if kind == "T" {
                Some(sym.trim_start_matches('_').to_owned())
            } else {
                None
            }
        })
        .collect();
    exported.sort();
    assert_eq!(
        exported,
        vec!["Boxed_free", "c_apply_cb", "c_make_box", "c_read_box"],
        "unexpected dynamic exports:\n{nm_text}"
    );
}
