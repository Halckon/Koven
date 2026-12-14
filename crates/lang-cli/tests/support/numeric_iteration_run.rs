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
    run_command(Command::new(executable).stdout(stdout).stderr(stderr))
}

/// 可在启动前指定工作目录和栈限制，仍使用同一个执行时限。
pub(super) fn run_command(command: &mut Command) -> Output {
    let mut child = command.spawn().expect("bounded iteration program starts");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("child status").is_some() {
            return child.wait_with_output().expect("reap bounded program");
        }
        if start.elapsed() >= Duration::from_secs(10) {
            child.kill().expect("stop only this timed out child");
            let output = child.wait_with_output().expect("reap timed out child");
            panic!("bounded iteration exceeded 10 seconds: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
