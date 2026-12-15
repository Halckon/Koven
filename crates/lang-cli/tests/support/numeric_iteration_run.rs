//! A successful, bounded source program, with a deadline for compiler regressions.
use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

pub(super) fn run(executable: &Path) -> Output {
    run_with_stdout(executable, Stdio::piped())
}

pub(super) fn run_with_stdout(executable: &Path, stdout: Stdio) -> Output {
    run_with_streams(executable, stdout, Stdio::piped())
}

/// 调用方指定两条输出流，例如把其中一条接到已关闭读端的管道。
pub(super) fn run_with_streams(executable: &Path, stdout: Stdio, stderr: Stdio) -> Output {
    run_with_streams_and_timeout(executable, stdout, stderr, Duration::from_secs(30))
}

pub(super) fn run_with_streams_and_timeout(
    executable: &Path,
    stdout: Stdio,
    stderr: Stdio,
    timeout: Duration,
) -> Output {
    let mut child = Command::new(executable)
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
        .expect("bounded numeric iteration program starts");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("child status").is_some() {
            return child.wait_with_output().expect("reap bounded program");
        }
        if start.elapsed() >= timeout {
            child.kill().expect("stop only this timed out child");
            let output = child.wait_with_output().expect("reap timed out child");
            panic!("{} exceeded {timeout:?}: {output:?}", executable.display());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
