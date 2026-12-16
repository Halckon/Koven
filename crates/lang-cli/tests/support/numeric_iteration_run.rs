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

/// 指定时限运行；仅 native_cli 使用，project_cli 共用本模块但不调用它。
#[allow(dead_code)]
pub(super) fn run_with_streams_and_timeout(
    executable: &Path,
    stdout: Stdio,
    stderr: Stdio,
    timeout: Duration,
) -> Output {
    run_command_with_timeout(
        Command::new(executable).stdout(stdout).stderr(stderr),
        timeout,
    )
}

/// 可在启动前指定工作目录和栈限制，仍使用同一个执行时限。
pub(super) fn run_command(command: &mut Command) -> Output {
    run_command_with_timeout(command, Duration::from_secs(30))
}

/// 启动已配置好的命令，在 `timeout` 内等待结束；超时只终止这一子进程。
fn run_command_with_timeout(command: &mut Command, timeout: Duration) -> Output {
    let program = command.get_program().to_owned();
    let mut child = command.spawn().expect("bounded iteration program starts");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("child status").is_some() {
            return child.wait_with_output().expect("reap bounded program");
        }
        if start.elapsed() >= timeout {
            child.kill().expect("stop only this timed out child");
            let output = child.wait_with_output().expect("reap timed out child");
            panic!(
                "{} exceeded {timeout:?}: {output:?}",
                program.to_string_lossy()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
