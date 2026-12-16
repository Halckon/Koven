//! Test-case supervision until both the child and its output streams finish.

use super::{
    GroupCancellation, POLL, RunControl, TestRunOutcome, pipes::Pipes, signal_group,
    spawn_captured, terminate_and_reap, wait_child,
};
use std::{
    io,
    path::Path,
    process::{Child, Command, ExitStatus, Output},
    time::{Duration, Instant},
};

impl RunControl {
    /// `exit_marker` 位于该测试的私有临时目录且事先不存在；子进程只有经 `exitProcess`
    /// 结束时才会创建它（SPEC-0969），据此判定 exited，不读用户输出、不看退出码。
    pub(crate) fn test_output(
        &self,
        executable: &Path,
        cwd: &Path,
        timeout: Duration,
        exit_marker: &Path,
    ) -> io::Result<TestRunOutcome> {
        let mut command = Command::new(executable);
        command
            .current_dir(cwd)
            .env(lang_codegen::TEST_EXIT_MARKER_VARIABLE, exit_marker);
        let mut outcome = self.capture_test(&mut command, timeout)?;
        if let TestRunOutcome::Completed { exited, .. } = &mut outcome {
            *exited = exit_marker.try_exists()?;
        }
        Ok(outcome)
    }

    pub(super) fn capture_test(
        &self,
        command: &mut Command,
        timeout: Duration,
    ) -> io::Result<TestRunOutcome> {
        if let Some(signal) = self.cancelled() {
            return Ok(TestRunOutcome::Cancelled(signal));
        }
        let mut child = spawn_captured(command)?;
        let started = Instant::now();
        let result = Pipes::take(&mut child).and_then(|mut pipes| {
            let (status, timed_out) =
                self.collect_test(&mut child, &mut pipes, started, timeout)?;
            Ok((pipes, status, timed_out))
        });
        // Errors here precede reap, so the group identity is still reserved.
        let (mut pipes, status, timed_out) = match result {
            Ok(completed) => completed,
            Err(error) => {
                terminate_and_reap(&mut child)?;
                return Err(error);
            }
        };
        if let Some(signal) = self.cancelled() {
            return Ok(TestRunOutcome::Cancelled(signal));
        }
        if timed_out {
            // The group has been killed. Preserve any queued prefix without
            // waiting for EOF from a pipe descriptor passed outside the group.
            pipes.drain_after_timeout()?;
        }
        Ok(TestRunOutcome::Completed {
            timed_out,
            stdout_truncated: pipes.stdout.truncated,
            stderr_truncated: pipes.stderr.truncated,
            exited: false,
            output: Output {
                status,
                stdout: pipes.stdout.bytes,
                stderr: pipes.stderr.bytes,
            },
        })
    }

    fn collect_test(
        &self,
        child: &mut Child,
        pipes: &mut Pipes,
        started: Instant,
        timeout: Duration,
    ) -> io::Result<(ExitStatus, bool)> {
        let mut cancellation = GroupCancellation::default();
        loop {
            if let Some(signal) = self.cancelled() {
                cancellation.forward(child, signal)?;
                if cancellation.killed {
                    return wait_child(child).map(|status| (status, false));
                }
            } else if started.elapsed() >= timeout {
                signal_group(child, libc::SIGKILL)?;
                return wait_child(child).map(|status| (status, true));
            }
            // Keep the leader unreaped while descendants hold pipes. Its PID
            // reserves the group identity for any later cancellation or timeout.
            if lang_cli_kernel::run_control::can_reap_child(
                pipes.stdout.closed(),
                pipes.stderr.closed(),
                cancellation.forwarded.is_some(),
                cancellation.killed,
            ) {
                match child.try_wait() {
                    Ok(Some(status)) => return Ok((status, false)),
                    Ok(None) => {}
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
            let wait = if cancellation.forwarded.is_some() {
                POLL
            } else {
                POLL.min(timeout.saturating_sub(started.elapsed()))
            };
            pipes.poll(wait)?;
        }
    }
}
