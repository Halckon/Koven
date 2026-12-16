//! Stream one complete test event at a time. Only summary counts survive the event.
use crate::{MessageFormat, run_control::TestRunOutcome, unit_build::TestEntry};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    os::unix::process::ExitStatusExt,
    time::Duration,
};

pub(super) struct Summary {
    selected: usize,
    filtered_out: usize,
    list: bool,
    pub(super) passed: usize,
    pub(super) failed: usize,
}
impl Summary {
    pub(super) fn new(selected: usize, filtered_out: usize, list: bool) -> Self {
        Self {
            selected,
            filtered_out,
            list,
            passed: 0,
            failed: 0,
        }
    }
}

pub(super) struct Reporter<'a> {
    out: &'a mut dyn Write,
    format: MessageFormat,
}
impl<'a> Reporter<'a> {
    pub(super) fn new(out: &'a mut dyn Write, format: MessageFormat) -> Self {
        Self { out, format }
    }
    fn event(&mut self, mut value: Value) -> io::Result<()> {
        value["schema"] = json!("koven.test-event");
        value["version"] = json!(1);
        serde_json::to_writer(&mut self.out, &value)?;
        self.out.write_all(b"\n")?;
        self.out.flush()
    }
    pub(super) fn listed(&mut self, test: &TestEntry) -> io::Result<()> {
        match self.format {
            MessageFormat::Human => writeln!(
                self.out,
                "{} ({}:{}:{})",
                test.name, test.path, test.line, test.column
            ),
            MessageFormat::Json => {
                self.event(json!({"event":"listed","name":test.name,"location":location(test)}))
            }
        }
    }
    pub(super) fn completed(
        &mut self,
        test: &TestEntry,
        outcome: TestRunOutcome,
        elapsed: Duration,
        timeout: Duration,
    ) -> io::Result<bool> {
        let TestRunOutcome::Completed {
            output,
            timed_out,
            stdout_truncated,
            stderr_truncated,
            exited,
        } = outcome
        else {
            return Err(io::Error::other(
                "cancelled test cannot produce a completed event",
            ));
        };
        let code = output.status.code();
        let signal = output.status.signal();
        // SPEC-0969：主动退出先于退出码判定，`exitProcess(0)` 不记 passed，
        // `exitProcess(1)` 也不冒充 returned-error；被信号终止的进程不会留下标记。
        let label = if timed_out {
            "timeout"
        } else if exited {
            "exited"
        } else if output.status.success() {
            "passed"
        } else if test.returns_result && code == Some(1) {
            "returned-error"
        } else if signal == Some(libc::SIGABRT) {
            "aborted"
        } else {
            "crashed"
        };
        let passed = label == "passed";
        match self.format {
            MessageFormat::Json => self.event(json!({
                "event": "test",
                "name": test.name,
                "location": location(test),
                "outcome": label,
                "duration_ms": elapsed.as_millis(),
                "exit_code": code,
                "signal": signal,
                "timeout_seconds": timed_out.then_some(timeout.as_secs()),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr),
                "stdout_truncated": stdout_truncated,
                "stderr_truncated": stderr_truncated
            }))?,
            MessageFormat::Human => {
                if passed {
                    writeln!(self.out, "test {} ... ok", test.name)?;
                } else {
                    writeln!(
                        self.out,
                        "test {} ... FAILED ({label}, {}:{}:{})",
                        test.name, test.path, test.line, test.column
                    )?;
                    for (name, bytes, truncated) in [
                        ("stdout", output.stdout, stdout_truncated),
                        ("stderr", output.stderr, stderr_truncated),
                    ] {
                        if !bytes.is_empty() {
                            writeln!(self.out, "{name}: {}", String::from_utf8_lossy(&bytes))?;
                        }
                        if truncated {
                            writeln!(self.out, "[{name} truncated]")?;
                        }
                    }
                }
                self.out.flush()?;
            }
        }
        Ok(passed)
    }
    pub(super) fn summary(&mut self, s: &Summary, status: &str) -> io::Result<()> {
        let not_run = s.selected - s.failed - s.passed;
        match self.format {
            MessageFormat::Json => self.event(json!({
                "event": "summary",
                "mode": if s.list { "list" } else { "run" },
                "status": status,
                "selected": s.selected,
                "filtered_out": s.filtered_out,
                "passed": s.passed,
                "failed": s.failed,
                "not_run": not_run
            })),
            MessageFormat::Human if status == "listed" => {
                writeln!(
                    self.out,
                    "{} tests listed; {} filtered out",
                    s.selected, s.filtered_out
                )
            }
            MessageFormat::Human => {
                let label = if status == "no-tests" {
                    "no tests ran"
                } else {
                    status
                };
                writeln!(
                    self.out,
                    "result: {label}. {} passed; {} failed; {not_run} not run; {} filtered out",
                    s.passed, s.failed, s.filtered_out
                )
            }
        }
    }
}
fn location(test: &TestEntry) -> Value {
    json!({"path":test.path,"line":test.line,"column":test.column})
}
