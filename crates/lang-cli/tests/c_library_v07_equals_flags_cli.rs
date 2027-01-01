//! End-to-end C ABI v0.7 tests for `--flag=value` forms, empty-value rejection,
//! and duplicate single-value flag rejection in library build mode.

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
            "koven-c-lib-v07-eqflags-{prefix}-{}-{nanos}-{id}",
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
fn cli_v07_accepts_equals_forms_and_rejects_empty_or_duplicate_single_value_flags() {
    let dir = TempDir::create("eq");
    let ko = dir.path().join("eq.ko");
    fs::write(&ko, "fun doubleIt(x: Int): Int { return x * 2 }\n").expect("write source");
    let dist = dir.path().join("dist");
    let ko_str = ko.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    let ok = run_kovenc(&[
        "build",
        ko_str,
        "--lib-kind=static",
        "--lib-name=eq_demo",
        "--header-name=eq_api.h",
        &format!("--out-dir={dist_str}"),
        "--export=doubleIt:c_double_it",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "equals-form build failed:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(dist.join("libeq_demo.a").exists());
    assert!(dist.join("eq_api.h").exists());

    let bad_dist = dir.path().join("bad_dist");
    let bad_dist_str = bad_dist.to_str().unwrap();
    let bad_cases: &[Vec<String>] = &[
        vec![
            "build".into(),
            ko_str.into(),
            "--lib-kind=static".into(),
            "--lib-name=".into(),
            format!("--out-dir={bad_dist_str}"),
            "--export=doubleIt:c_d".into(),
        ],
        vec![
            "build".into(),
            ko_str.into(),
            "--lib-kind=static".into(),
            "--lib-name=bad".into(),
            "--header-name=".into(),
            format!("--out-dir={bad_dist_str}"),
            "--export=doubleIt:c_d".into(),
        ],
        vec![
            "build".into(),
            ko_str.into(),
            "--lib-kind=static".into(),
            "--lib-name=bad".into(),
            "--out-dir=".into(),
            "--export=doubleIt:c_d".into(),
        ],
        vec![
            "build".into(),
            ko_str.into(),
            "--lib-kind=static".into(),
            "--lib-name".into(),
            "one".into(),
            "--lib-name=two".into(),
            format!("--out-dir={bad_dist_str}"),
            "--export=doubleIt:c_d".into(),
        ],
        vec![
            "build".into(),
            ko_str.into(),
            "--lib-kind=static".into(),
            "--lib-name=bad".into(),
            format!("--out-dir={bad_dist_str}"),
            "--export=".into(),
        ],
    ];

    for owned_args in bad_cases {
        let refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = run_kovenc(&refs);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit code 2 for {refs:?}, got {:?}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !bad_dist.exists(),
        "rejected equals-form CLI calls must fail before touching disk"
    );
}
