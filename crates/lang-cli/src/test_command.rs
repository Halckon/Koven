//! Run tests selected from one immutable user project snapshot.
mod report;
mod timings;
pub(crate) use timings::Timings;

use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
    time::{Duration, Instant},
};

use crate::{
    MessageFormat,
    linker::{LinkerError, link_native_object},
    project_build::{ProjectBuildError, prepare_test_project_unit},
    project_command::TemporaryDirectory,
    run_control::{RunControl, TestRunOutcome},
    unit_build::{TestEntry, TestSuite, UnitBuildError, discover_tests, emit_test_object},
};
use report::{Reporter, Summary};

pub(super) const USAGE: &str = "usage: kovenc test --project <project.toml> [--filter <text>] [--list] [--test-timeout <seconds>]\n       kovenc test --workspace <project.toml> --member <name> [--filter <text>] [--list] [--test-timeout <seconds>]";

struct Options<'a> {
    manifest: &'a Path,
    filter: Option<&'a str>,
    list: bool,
    timeout: Duration,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [OsString]) -> Result<Self, &'static str> {
        let mut args = args.iter();
        let mut manifest = None;
        let mut filter = None;
        let mut timeout = None;
        let mut list = false;
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--project") if manifest.is_none() => {
                    let path = args
                        .next()
                        .filter(|p| !p.is_empty())
                        .ok_or("expected a manifest path after --project")?;
                    manifest = Some(Path::new(path));
                }
                Some("--list") if !list => list = true,
                Some("--filter") if filter.is_none() => {
                    let value = args
                        .next()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .ok_or("expected nonempty UTF-8 text after --filter")?;
                    filter = Some(value);
                }
                Some("--test-timeout") if timeout.is_none() => {
                    let seconds = args
                        .next()
                        .and_then(|s| s.to_str())
                        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|n| *n > 0)
                        .ok_or("expected positive whole seconds after --test-timeout")?;
                    timeout = Some(Duration::from_secs(seconds));
                }
                _ => return Err("unknown or duplicate test option"),
            }
        }
        Ok(Self {
            manifest: manifest.ok_or("expected --project <project.toml>")?,
            filter,
            list,
            timeout: timeout.unwrap_or(Duration::from_secs(60)),
        })
    }
}

pub(super) fn execute(
    args: &[OsString],
    format: MessageFormat,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let result = execute_inner(args, format, out, err);
    match result.and_then(|status| {
        out.flush()?;
        err.flush()?;
        Ok(status)
    }) {
        Ok(status) => ExitCode::from(status),
        Err(_) => ExitCode::from(2),
    }
}

fn execute_inner(
    args: &[OsString],
    format: MessageFormat,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<u8> {
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(message) => {
            writeln!(err, "error: {message}\n{USAGE}")?;
            return Ok(2);
        }
    };
    let control = match RunControl::install() {
        Ok(c) => c,
        Err(e) => {
            writeln!(err, "error: cannot supervise project tests: {e}")?;
            return Ok(2);
        }
    };
    let mut timings = Timings::from_env();
    let project;
    let discovered =
        match timings.measure("prepare", || prepare_test_project_unit(options.manifest)) {
            Ok(prepared) => {
                project = prepared;
                timings
                    .measure("discover", || discover_tests(&project))
                    .map_err(ProjectBuildError::from)
            }
            Err(error) => Err(error),
        };
    if let Some(signal) = control.cancelled() {
        control.finish()?;
        return Ok(interrupt_status(signal));
    }
    let (suite, mut tests) = match discovered {
        Ok(value) => value,
        Err(error) => {
            let code = match error {
                ProjectBuildError::Unit(e) => render_unit_error(e, format, err)?,
                other => {
                    writeln!(err, "error: {other}")?;
                    2
                }
            };
            let status = control.cancelled().map_or(code, interrupt_status);
            control.finish()?;
            return Ok(status);
        }
    };
    let all = tests.len();
    if let Some(filter) = options.filter {
        tests.retain(|test| test.name.contains(filter));
    }
    let mut summary = Summary::new(tests.len(), all - tests.len(), options.list);
    let mut reporter = Reporter::new(out, format);
    let mut status = 0;
    let mut interrupted = None;
    let cwd = options
        .manifest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    for test in &tests {
        if control.cancelled().is_some() {
            break;
        }
        if options.list {
            reporter.listed(test)?;
            continue;
        }
        match run_one(&suite, test, cwd, options.timeout, &control, &mut timings) {
            Ok((TestRunOutcome::Cancelled(signal), _)) => {
                interrupted = Some(signal);
                break;
            }
            Ok((outcome, elapsed)) => {
                if control.cancelled().is_some() {
                    break;
                }
                let passed = reporter.completed(test, outcome, elapsed, options.timeout)?;
                if passed {
                    summary.passed += 1;
                } else {
                    summary.failed += 1;
                }
            }
            Err(e) => {
                // A closed diagnostic stream must not prevent delivering the
                // terminal error event to an independent stdout consumer.
                let _ = match e {
                    TestError::Unit(e) => render_unit_error(e, format, err).map(|_| ()),
                    TestError::Host(message) => writeln!(err, "error: {message}"),
                };
                status = 2;
                break;
            }
        }
    }
    let signal = interrupted.or_else(|| control.cancelled());
    // The final event commits this status. Keep the handler installed while
    // publishing it so a late signal cannot tear a JSON line in half.
    let label = if let Some(signal) = signal {
        status = interrupt_status(signal);
        "interrupted"
    } else if status == 2 {
        "error"
    } else if options.list {
        "listed"
    } else if tests.is_empty() {
        status = 1;
        "no-tests"
    } else if summary.failed > 0 {
        status = 1;
        "failed"
    } else {
        "passed"
    };
    reporter.summary(&summary, label)?;
    out.flush()?;
    if let Err(error) = control.finish() {
        writeln!(err, "error: cannot restore signal handlers: {error}")?;
        return Ok(2);
    }
    if status == 0 {
        timings.publish(err)?;
    }
    Ok(status)
}

fn interrupt_status(signal: i32) -> u8 {
    lang_cli_kernel::signal_exit_status::cancelled_signal_exit_code(signal)
}

fn render_unit_error(
    error: UnitBuildError,
    format: MessageFormat,
    err: &mut dyn Write,
) -> io::Result<u8> {
    if let UnitBuildError::FrontendDiagnostics { human, json } = error {
        err.write_all(match format {
            MessageFormat::Human => human.as_bytes(),
            MessageFormat::Json => json.as_bytes(),
        })?;
        Ok(1)
    } else {
        writeln!(err, "error: {error}")?;
        Ok(2)
    }
}

enum TestError {
    Unit(UnitBuildError),
    Host(String),
}

fn run_one(
    suite: &TestSuite<'_>,
    test: &TestEntry,
    cwd: &Path,
    timeout: Duration,
    control: &RunControl,
    timings: &mut Timings,
) -> Result<(TestRunOutcome, Duration), TestError> {
    let directory = TemporaryDirectory::create()
        .map_err(|e| TestError::Host(format!("cannot reserve test directory: {e}")))?;
    let result = (|| {
        let dir =
            std::path::absolute(directory.path()).map_err(|e| TestError::Host(e.to_string()))?;
        let object = dir.join("test.o");
        let exe = dir.join("test");
        emit_test_object(suite, test, &object, timings).map_err(TestError::Unit)?;
        match timings.measure("link", || link_native_object(&object, &exe, Some(control))) {
            Ok(()) => {}
            Err(LinkerError::Cancelled { signal }) => {
                return Ok((TestRunOutcome::Cancelled(signal), Duration::ZERO));
            }
            Err(e) => return Err(TestError::Host(format!("test linker failed: {e:?}"))),
        }
        let start = Instant::now();
        let outcome = control
            .test_output(&exe, cwd, timeout, &dir.join("exited"))
            .map_err(|e| TestError::Host(format!("cannot supervise {}: {e}", test.name)))?;
        let elapsed = start.elapsed();
        timings.record_run(elapsed);
        Ok((outcome, elapsed))
    })();
    directory
        .cleanup()
        .map_err(|e| TestError::Host(format!("cannot clean test directory: {e}")))?;
    result
}
