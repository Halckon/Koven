//! ADR-0050 阶段 A（K02）CLI 影子开关的进程级验收：
//! `KOVEN_OWNERSHIP_SHADOW_K02=1` 只向 stderr 追加 `ownership-shadow-k02:` 报告，
//! 不改变诊断、stdout、退出码，也不污染既有 `KOVEN_OWNERSHIP_SHADOW=1` 输出。

#[path = "ownership_k02_shadow_cli/assembly.rs"]
mod assembly;

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-k02-shadow-cli-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("temp dir must be creatable");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SHADOW: &str = "KOVEN_OWNERSHIP_SHADOW";
const SHADOW_K02: &str = "KOVEN_OWNERSHIP_SHADOW_K02";

fn run_check_pair(text: &str) -> (Output, Output) {
    let dir = TempDir::create();
    let file = dir.0.join("main.ko");
    fs::write(&file, text).expect("source must be writable");
    check_in(&dir, &["main.ko"])
}

fn check_in(dir: &TempDir, args: &[&str]) -> (Output, Output) {
    run_in(dir, "check", args)
}

fn run_in(dir: &TempDir, command: &str, args: &[&str]) -> (Output, Output) {
    let run = |k02: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        cmd.current_dir(&dir.0)
            .arg(command)
            .args(args)
            .env_remove(SHADOW)
            .env_remove(SHADOW_K02);
        if k02 {
            cmd.env(SHADOW_K02, "1");
        }
        cmd.output().expect("kovenc must start")
    };
    (run(false), run(true))
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr must be UTF-8")
}

fn assert_only_k02_report_added(off: &Output, on: &Output) -> String {
    assert!(!stderr(off).contains("ownership-shadow-k02"));
    assert_eq!(on.status.code(), off.status.code());
    assert_eq!(on.stdout, off.stdout);
    let on_err = stderr(on);
    let report: String = on_err
        .lines()
        .filter(|line| line.starts_with("ownership-shadow-k02: "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(
        on_err.strip_prefix(&report),
        Some(stderr(off).as_str()),
        "K02 shadow report must precede unchanged diagnostics"
    );
    report
}

#[test]
fn k02_switch_reports_cleanup_and_multi_error_agreements_without_changing_check() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun take(own h: Handle): Unit {}
fun main(): Unit {
    val a = Handle(1)
    val b = Handle(2)
    take(a)
}
"#;
    let (off, on) = run_check_pair(accepted);
    assert!(off.status.success(), "{}", stderr(&off));
    let report = assert_only_k02_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=2 without_unit_drops=0 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );

    let rejected = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}
fun twice(): Unit {
    val a = Token(1)
    take(a)
    take(a)
    take(a)
}
"#;
    let (off, on) = run_check_pair(rejected);
    assert_eq!(off.status.code(), Some(1));
    assert_eq!(stderr(&off).matches("L0131").count(), 2);
    let report = assert_only_k02_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow-k02: functions=2 agree_diag=1 agree_cleanup=0 without_unit_drops=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );
}

#[test]
fn legacy_shadow_switch_does_not_emit_k02_lines_and_non_one_values_stay_off() {
    let source = "class R(val n: Int)\nfun main(): Unit { val r = R(1) }\n";
    let dir = TempDir::create();
    let file = dir.0.join("main.ko");
    fs::write(&file, source).expect("source must be writable");
    let legacy_only = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .arg("check")
        .arg(&file)
        .env(SHADOW, "1")
        .env_remove(SHADOW_K02)
        .output()
        .expect("kovenc must start");
    assert!(stderr(&legacy_only).contains("ownership-shadow: "));
    assert!(!stderr(&legacy_only).contains("ownership-shadow-k02: "));
    for value in ["0", "true", ""] {
        let out = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("check")
            .arg(&file)
            .env_remove(SHADOW)
            .env(SHADOW_K02, value)
            .output()
            .expect("kovenc must start");
        assert!(
            !stderr(&out).contains("ownership-shadow-k02"),
            "value {value:?} must not enable K02 shadow"
        );
    }
}
