//! SPEC-0971：macOS `leaks --atExit` 检查 NET1 `TcpStream` 回环程序在进程退出时没有堆泄漏。
//!
//! 程序集与 `lang-codegen` 的 sanitizer 导出共用（`tests/fixtures/net_stream_programs.rs`），
//! 入口与 CLI 测试相同：单文件与项目两个入口，条件关闭只走单文件入口。
//!
//! 每个程序、每个入口分两步：
//! 1. 直接运行：退出码 0，stdout 逐字节等于期望，stderr 为空。程序自身的输出在这里判定，
//!    之后 `leaks` 的任何异常都不会是程序崩溃或输出错误。
//! 2. `/usr/bin/leaks --atExit -- <binary>`：目标继承 `leaks` 的 stdout，程序输出在前、`leaks`
//!    报告在后（运行时的 stdout 写入是无缓冲 write-all，退出前已全部写出）。以第一个以
//!    `Process` 或 `leaks` 开头的行切分；前段须仍等于期望输出，后段须恰有一行汇总且为
//!    `0 leaks for 0 total leaked bytes`，`leaks` 退出码须为 0（1 = 有泄漏，>1 = 错误）。
//!
//! `leaks` 不存在、无法启动、以 0／1 以外的状态结束、超时或报告里没有可解析的汇总行时，
//! 测试失败并以 `environment blocked:` 开头：`leaks` 没能检查进程，这不是通过。
//! 发现泄漏时以 `MallocStackLogging=1` 再跑一次，把带分配栈的报告附在失败信息里。
//!
//! `leaks` 测试本身只在 macOS 上编译；切分与判定逻辑在所有平台编译，并由样例报告自检。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::{
    ffi::OsStr,
    fmt::Display,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use super::{TestDirectory, bounded_iteration_run, run};

#[path = "../../../lang-codegen/tests/fixtures/net_stream_programs.rs"]
mod net_stream_programs;
use net_stream_programs::{PRELUDE, PROGRAMS, SINGLE_ENTRY_ONLY};

const LEAKS: &str = "/usr/bin/leaks";
const LEAKS_TIMEOUT: Duration = Duration::from_secs(120);
const CLEAN_SUMMARY: &str = "0 leaks for 0 total leaked bytes";

fn blocked(what: &str, detail: impl Display) -> ! {
    panic!("environment blocked: {what}: {detail}")
}

/// `leaks` 报告里的汇总行：`Process <pid>: <n> leak(s) for <m> total leaked bytes.`
#[derive(Debug, PartialEq, Eq)]
struct LeakSummary {
    leaks: u64,
    bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Clean,
    /// 程序输出不符或发现泄漏：被测程序的问题。
    Failed(String),
    /// `leaks` 没能检查进程：环境问题。
    Blocked(String),
}

/// 第一行以 `Process` 或 `leaks` 开头处切分；期望的程序输出没有这样的行。
fn split_leaks_stdout(stdout: &[u8]) -> (&[u8], &[u8]) {
    let mut start = 0;
    while start < stdout.len() {
        let line = &stdout[start..];
        if line.starts_with(b"Process") || line.starts_with(b"leaks") {
            return stdout.split_at(start);
        }
        match line.iter().position(|&byte| byte == b'\n') {
            Some(end) => start += end + 1,
            None => break,
        }
    }
    (stdout, &[])
}

fn parse_summary_line(line: &str) -> Option<LeakSummary> {
    let rest = line.trim().strip_prefix("Process ")?;
    let (pid, counts) = rest.split_once(": ")?;
    if pid.is_empty() || !pid.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let words: Vec<&str> = counts.split_whitespace().collect();
    match words.as_slice() {
        [
            leaks,
            "leak" | "leaks",
            "for",
            bytes,
            "total",
            "leaked",
            "bytes.",
        ] => Some(LeakSummary {
            leaks: leaks.parse().ok()?,
            bytes: bytes.parse().ok()?,
        }),
        _ => None,
    }
}

fn leak_summary(report: &str) -> Result<LeakSummary, String> {
    let mut summaries = report
        .lines()
        .filter(|line| line.contains("total leaked bytes"))
        .map(|line| parse_summary_line(line).ok_or_else(|| format!("unparsable summary {line:?}")));
    match (summaries.next(), summaries.next()) {
        (Some(summary), None) => summary,
        (None, _) => Err("the leaks report has no `total leaked bytes` summary line".to_owned()),
        (Some(_), Some(_)) => Err("the leaks report has more than one summary line".to_owned()),
    }
}

/// 由 `leaks` 的退出码与 stdout 判定；`expected` 是程序自身应写出的 stdout。
fn leaks_verdict(status: Option<i32>, stdout: &[u8], expected: &[u8]) -> Verdict {
    if !matches!(status, Some(0 | 1)) {
        return Verdict::Blocked(format!(
            "leaks exited with {status:?} (>1 is a leaks error)"
        ));
    }
    let (program, report) = split_leaks_stdout(stdout);
    let report = String::from_utf8_lossy(report);
    let summary = match leak_summary(&report) {
        Ok(summary) => summary,
        Err(reason) => return Verdict::Blocked(reason),
    };
    if program != expected {
        return Verdict::Failed(format!(
            "program stdout under leaks was {:?}, expected {:?}",
            String::from_utf8_lossy(program),
            String::from_utf8_lossy(expected)
        ));
    }
    if summary != (LeakSummary { leaks: 0, bytes: 0 }) || !report.contains(CLEAN_SUMMARY) {
        return Verdict::Failed(format!(
            "leaks found {} leak(s) for {} byte(s)",
            summary.leaks, summary.bytes
        ));
    }
    if status != Some(0) {
        return Verdict::Failed("leaks exited with 1 although its summary is clean".to_owned());
    }
    Verdict::Clean
}

struct LeaksRun {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl LeaksRun {
    fn describe(&self) -> String {
        format!(
            "leaks status {:?}\n--- leaks stdout ---\n{}\n--- leaks stderr ---\n{}",
            self.status.code(),
            String::from_utf8_lossy(&self.stdout),
            String::from_utf8_lossy(&self.stderr)
        )
    }
}

/// 输出写入文件而不是管道：报告可能很长，轮询等待时不会因管道写满而卡住。
fn run_under_leaks(
    directory: &TestDirectory,
    label: &str,
    executable: &Path,
    stack_logging: bool,
) -> LeaksRun {
    let stdout_path = directory.join(&format!("{label}.leaks.stdout"));
    let stderr_path = directory.join(&format!("{label}.leaks.stderr"));
    let mut command = Command::new(LEAKS);
    command
        .args(["--atExit", "--"])
        .arg(executable)
        .stdin(Stdio::null())
        .stdout(fs::File::create(&stdout_path).unwrap())
        .stderr(fs::File::create(&stderr_path).unwrap());
    if stack_logging {
        command.env("MallocStackLogging", "1");
    } else {
        command.env_remove("MallocStackLogging");
    }
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| blocked(&format!("{label}: cannot start {LEAKS}"), error));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("leaks status") {
            break status;
        }
        if start.elapsed() >= LEAKS_TIMEOUT {
            child.kill().expect("stop only this leaks process");
            child.wait().expect("reap timed out leaks");
            blocked(
                &format!("{label}: {LEAKS}"),
                format!(
                    "did not finish within {LEAKS_TIMEOUT:?} although the program alone exited \
                     normally\n--- leaks stdout ---\n{}\n--- leaks stderr ---\n{}",
                    String::from_utf8_lossy(&fs::read(&stdout_path).unwrap_or_default()),
                    String::from_utf8_lossy(&fs::read(&stderr_path).unwrap_or_default())
                ),
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    LeaksRun {
        status,
        stdout: fs::read(&stdout_path).unwrap(),
        stderr: fs::read(&stderr_path).unwrap(),
    }
}

const MANIFEST: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n";

/// 与 `assert_both_native_streams` 相同的两个入口构建；返回可执行文件路径。
fn build_entry(directory: &TestDirectory, entry: &str, source_text: &str) -> PathBuf {
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    if !source.exists() {
        fs::create_dir(directory.join("src")).unwrap();
        fs::write(&source, source_text).unwrap();
        fs::write(&manifest, MANIFEST).unwrap();
    }
    let executable = directory.join(entry);
    let built = if entry == "single" {
        run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            executable.as_os_str(),
        ])
    } else {
        run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
            OsStr::new("-o"),
            executable.as_os_str(),
        ])
    };
    assert_eq!(built.status.code(), Some(0), "{entry}: {built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{entry}: {built:?}"
    );
    executable
}

/// 检查一个入口；程序问题返回 `Err`，环境问题直接以 `environment blocked:` 失败。
fn check_entry(
    directory: &TestDirectory,
    label: &str,
    executable: &Path,
    expected: &[u8],
) -> Result<(), String> {
    let plain = bounded_iteration_run::run(executable);
    if plain.status.code() != Some(0) || plain.stdout != expected || !plain.stderr.is_empty() {
        return Err(format!(
            "{label}: program alone did not print {:?} with status 0: {plain:?}",
            String::from_utf8_lossy(expected)
        ));
    }
    let observed = run_under_leaks(directory, label, executable, false);
    match leaks_verdict(observed.status.code(), &observed.stdout, expected) {
        Verdict::Clean => Ok(()),
        Verdict::Blocked(reason) => blocked(
            &format!("{label}: {LEAKS} could not examine the process"),
            format!("{reason}\n{}", observed.describe()),
        ),
        Verdict::Failed(reason) => {
            let stacks = run_under_leaks(directory, &format!("{label}-stacks"), executable, true);
            Err(format!(
                "{label}: {reason}\n{}\n=== rerun with MallocStackLogging=1 ===\n{}",
                observed.describe(),
                stacks.describe()
            ))
        }
    }
}

/// 逐程序、逐入口检查，返回全部程序问题；环境问题直接失败。
fn check_programs() -> Vec<String> {
    if !Path::new(LEAKS).is_file() {
        blocked("macOS leaks", format!("{LEAKS} is not installed"));
    }
    let mut failures = Vec::new();
    for (name, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}{body}");
        let directory = TestDirectory::create();
        let entries: &[&str] = if name == SINGLE_ENTRY_ONLY {
            &["single"]
        } else {
            &["single", "project"]
        };
        for &entry in entries {
            let executable = build_entry(&directory, entry, &source);
            let label = format!("{name}-{entry}");
            if let Err(failure) = check_entry(&directory, &label, &executable, expected) {
                failures.push(failure);
            }
        }
    }
    failures
}

#[cfg(target_os = "macos")]
#[test]
fn net_stream_programs_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = check_programs();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

const CLEAN_REPORT: &str = "Process:         single [41235]
Path:            /private/var/folders/xy/T/koven native cli test-1-0/single
Load Address:    0x100f3c000
Identifier:      single
Version:         0
Code Type:       ARM64
Platform:        macOS
Parent Process:  leaks [41234]

Date/Time:       2026-12-15 10:00:00.000 +0000
Launch Time:     2026-12-15 09:59:59.900 +0000
OS Version:      macOS 15.7 (24G222)
Report Version:  7
Analysis Tool:   /usr/bin/leaks

Physical footprint:         1201K
Physical footprint (peak):  1201K
Idle exit:                  untracked
----

leaks Report Version: 4.0, multi-line stacks
Process 41235: 211 nodes malloced for 17 KB
Process 41235: 0 leaks for 0 total leaked bytes.

";

const LEAKY_TAIL: &str = "leaks Report Version: 4.0, multi-line stacks
Process 41235: 213 nodes malloced for 17 KB
Process 41235: 2 leaks for 64 total leaked bytes.

    2 (64 bytes) ROOT LEAK: 0x600000c04000 [32]
       1 (32 bytes) 0x600000c04020 [32]
";

fn with_program(program: &str, report: &str) -> Vec<u8> {
    format!("{program}{report}").into_bytes()
}

#[test]
fn net_stream_leaks_report_parser_accepts_only_a_clean_summary() {
    let expected = b"exchanged\nok\n";
    let clean = with_program("exchanged\nok\n", CLEAN_REPORT);
    assert_eq!(
        split_leaks_stdout(&clean),
        (&expected[..], CLEAN_REPORT.as_bytes())
    );
    assert_eq!(
        leak_summary(CLEAN_REPORT),
        Ok(LeakSummary { leaks: 0, bytes: 0 })
    );
    assert_eq!(leaks_verdict(Some(0), &clean, expected), Verdict::Clean);

    // 报告前的 `leaks` 提示行算作报告，不算程序输出。
    let notice = with_program(
        "exchanged\nok\n",
        &format!("Process 41235 is not debuggable.\n{CLEAN_REPORT}"),
    );
    assert_eq!(leaks_verdict(Some(0), &notice, expected), Verdict::Clean);

    let leaky = with_program("exchanged\nok\n", LEAKY_TAIL);
    assert_eq!(
        leak_summary(LEAKY_TAIL),
        Ok(LeakSummary {
            leaks: 2,
            bytes: 64
        })
    );
    assert!(
        matches!(leaks_verdict(Some(1), &leaky, expected), Verdict::Failed(reason) if reason.contains("2 leak(s) for 64"))
    );
    let single = LEAKY_TAIL.replace("2 leaks for 64", "1 leak for 32");
    assert_eq!(
        leak_summary(&single),
        Ok(LeakSummary {
            leaks: 1,
            bytes: 32
        })
    );
    assert!(matches!(
        leaks_verdict(Some(0), &with_program("exchanged\nok\n", &single), expected),
        Verdict::Failed(_)
    ));

    // 程序输出不符：被测程序的失败，不是环境问题。
    let wrong = with_program("mismatch\nok\n", CLEAN_REPORT);
    assert!(
        matches!(leaks_verdict(Some(0), &wrong, expected), Verdict::Failed(reason) if reason.contains("mismatch"))
    );
    let missing_line = with_program("exchanged\n", CLEAN_REPORT);
    assert!(matches!(
        leaks_verdict(Some(0), &missing_line, expected),
        Verdict::Failed(_)
    ));
    // 干净汇总但退出码 1：矛盾，按失败处理。
    assert!(matches!(
        leaks_verdict(Some(1), &clean, expected),
        Verdict::Failed(_)
    ));
}

#[test]
fn net_stream_leaks_report_parser_treats_unexamined_processes_as_environment_blocked() {
    let expected = b"ok\n";
    let clean = with_program("ok\n", CLEAN_REPORT);
    for status in [Some(2), Some(255), None] {
        assert!(matches!(
            leaks_verdict(status, &clean, expected),
            Verdict::Blocked(_)
        ));
    }
    // `leaks` 拿不到任务端口时只有错误、没有汇总行。
    let refused =
        b"ok\nProcess 41235 is not debuggable.\nleaks[41234]: [fatal] unable to examine process\n";
    assert!(matches!(
        leaks_verdict(Some(0), refused, expected),
        Verdict::Blocked(reason) if reason.contains("no `total leaked bytes`")
    ));
    assert!(matches!(
        leaks_verdict(Some(0), b"ok\n", expected),
        Verdict::Blocked(_)
    ));
    let doubled = with_program("ok\n", &format!("{CLEAN_REPORT}{CLEAN_REPORT}"));
    assert!(matches!(
        leaks_verdict(Some(0), &doubled, expected),
        Verdict::Blocked(reason) if reason.contains("more than one")
    ));
    let garbled = with_program(
        "ok\n",
        &CLEAN_REPORT.replace("0 leaks for 0", "zero leaks for 0"),
    );
    assert!(matches!(
        leaks_verdict(Some(0), &garbled, expected),
        Verdict::Blocked(reason) if reason.contains("unparsable")
    ));
    assert_eq!(
        parse_summary_line("Process : 0 leaks for 0 total leaked bytes."),
        None
    );
}
