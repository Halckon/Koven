//! `kovenc` 编译器命令行入口。

mod bootstrap;
#[cfg(test)]
mod bootstrap_tests;

mod build_artifacts;
mod check_command;
mod diagnostic_renderer;
mod doc;
#[cfg(feature = "d10-catalog-experiment")]
mod experimental_d10_object;
#[cfg(feature = "d10-catalog-experiment")]
mod experimental_d10_split_object;
mod format;
mod linker;
mod machine_diagnostic_renderer;
mod native_command;
mod project;
mod project_build;
mod project_command;
mod run_control;
mod source_set;
mod standard_sources;
mod unit_build;

use std::{ffi::OsString, io::Write, process::ExitCode};

use format::CommandOutput;

const GLOBAL_USAGE: &str = "usage: kovenc [--message-format=human|json] <format|check|build|run|doc|source-set|help> ...\n";
const HELP: &str = "\
usage: kovenc [--message-format=human|json] <command> ...

commands:
  kovenc format [--check] <path>
  kovenc check <source.ko> [--source-root <dir>]
  kovenc check --project <project.toml>
  kovenc build <source.ko> [--source-root <dir>] [--entry <name>] -o <executable>
  kovenc build --project <project.toml> --entry <qualified-name> -o <executable>
  kovenc run <source.ko> [--source-root <dir>] [--entry <name>] [-- <program-arg>...]
  kovenc run --project <project.toml> --entry <qualified-name> [-- <program-arg>...]
  kovenc doc <path>
  kovenc source-set --project <project.toml>
  kovenc help | --help | -h

`--message-format` selects human diagnostics or JSON Lines on stderr.
`check` runs every frontend check used by `build` without selecting an entry or
generating code: exit 0 when clean, 1 with diagnostics, 2 on usage or operational errors.
";

#[derive(Clone, Copy)]
enum MessageFormat {
    Human,
    Json,
}

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    run(&arguments, &mut stdout, &mut stderr)
}

fn run(arguments: &[OsString], stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let (message_format, arguments) = match parse_global_options(arguments) {
        Ok(parsed) => parsed,
        Err(output) => return write_output(output, stdout, stderr),
    };
    let output = match arguments.split_first() {
        Some((command, _))
            if command
                .to_str()
                .is_some_and(lang_cli_kernel::cli_args::is_help_command) =>
        {
            let help = HELP.as_bytes().to_vec();
            #[cfg(feature = "d10-catalog-experiment")]
            let help = {
                let mut help = help;
                help.extend_from_slice(b"\nExperimental (builtin-only, object emission only):\n  kovenc experimental-d10-object <source.ko> --entry <name> -o <object>\n");
                help.extend_from_slice(b"  kovenc experimental-d10-split-object <source1.ko> <source2.ko> --entry <name> -o <object>\n");
                help
            };
            CommandOutput::success(help)
        }
        #[cfg(feature = "d10-catalog-experiment")]
        Some((command, rest)) if command == "experimental-d10-object" => {
            experimental_d10_object::execute(rest, message_format)
        }
        #[cfg(feature = "d10-catalog-experiment")]
        Some((command, rest)) if command == "experimental-d10-split-object" => {
            experimental_d10_split_object::execute(rest, message_format)
        }
        Some((command, rest)) if command == "source-set" => source_set::execute(rest),
        Some((command, rest)) if command == "doc" => doc::execute(rest, message_format),
        Some((command, rest)) if command == "format" => format::execute(rest, message_format),
        Some((command, rest)) if command == "check" => check_command::execute(rest, message_format),
        Some((command, rest)) if command == "build" => {
            native_command::execute_build(rest, message_format)
        }
        Some((command, rest)) if command == "run" => {
            let native_command::RunOutput {
                response,
                child_completed,
            } = native_command::execute_run(rest, message_format);
            if child_completed {
                return forward_child_output(response, stdout, stderr);
            }
            response
        }
        Some((command, _)) => global_usage(format!(
            "unknown command {}; expected `format`, `check`, `build`, `run`, `doc`, `source-set` or `help`",
            command.to_string_lossy()
        )),
        None => global_usage(
            "expected `format`, `check`, `build`, `run`, `doc`, `source-set` or `help` command",
        ),
    };

    write_output(output, stdout, stderr)
}

fn parse_global_options(
    arguments: &[OsString],
) -> Result<(MessageFormat, &[OsString]), CommandOutput> {
    let first = arguments.first().map(|a| a.to_string_lossy());
    let second = arguments.get(1).map(|a| a.to_string_lossy());
    match lang_cli_kernel::cli_args::parse_global_message_format(
        first.as_deref(),
        second.as_deref(),
    ) {
        Ok((fmt, consumed)) => {
            let message_format = match fmt {
                lang_cli_kernel::cli_args::CliMessageFormat::Human => MessageFormat::Human,
                lang_cli_kernel::cli_args::CliMessageFormat::Json => MessageFormat::Json,
            };
            Ok((message_format, &arguments[consumed..]))
        }
        Err(lang_cli_kernel::cli_args::GlobalOptionError::MissingValue) => {
            Err(global_usage("expected a value after `--message-format=`"))
        }
        Err(lang_cli_kernel::cli_args::GlobalOptionError::UnknownFormat) => {
            let value = first
                .as_deref()
                .and_then(|s| s.strip_prefix("--message-format="))
                .unwrap_or_default();
            Err(global_usage(format!("unknown message format {value}")))
        }
        Err(lang_cli_kernel::cli_args::GlobalOptionError::DuplicateOption) => Err(global_usage(
            "`--message-format` may only be specified once",
        )),
    }
}

fn global_usage(message: impl AsRef<str>) -> CommandOutput {
    CommandOutput::error(format!("error: {}\n{GLOBAL_USAGE}", message.as_ref()))
}

fn write_output(output: CommandOutput, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let write_ok =
        stdout.write_all(&output.stdout).is_ok() && stderr.write_all(&output.stderr).is_ok();
    let flush_ok = write_ok && stdout.flush().is_ok() && stderr.flush().is_ok();
    ExitCode::from(lang_cli_kernel::cli_args::exit_code_after_io(
        write_ok,
        flush_ok,
        output.status,
    ))
}

fn forward_child_output(
    output: CommandOutput,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    // 独立尝试转发两个流。外层写入或刷新失败时保留已确定的退出码。
    let _ = stdout.write_all(&output.stdout);
    let _ = stderr.write_all(&output.stderr);
    let _ = stdout.flush();
    let _ = stderr.flush();
    ExitCode::from(output.status)
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, io, process::ExitCode};

    use crate::format::CommandOutput;

    use super::{run, write_output};

    struct FailingWriter;

    impl io::Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("intentional write failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn missing_unknown_and_output_failures_exit_two_without_panicking() {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        assert_eq!(run(&[], &mut stdout, &mut stderr), ExitCode::from(2));
        assert!(stdout.is_empty());
        assert_eq!(
            String::from_utf8(stderr).expect("UTF-8 stderr"),
            "error: expected `format`, `check`, `build`, `run`, `doc`, `source-set` or `help` command\n\
             usage: kovenc [--message-format=human|json] <format|check|build|run|doc|source-set|help> ...\n"
        );

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        assert_eq!(
            run(&[OsString::from("unknown")], &mut stdout, &mut stderr),
            ExitCode::from(2)
        );
        assert!(
            String::from_utf8(stderr)
                .expect("UTF-8 stderr")
                .contains("unknown command unknown")
        );

        assert_eq!(
            write_output(
                CommandOutput::success(b"formatted".to_vec()),
                &mut FailingWriter,
                &mut Vec::new()
            ),
            ExitCode::from(2)
        );
        assert_eq!(
            write_output(
                CommandOutput::usage("failure"),
                &mut Vec::new(),
                &mut FailingWriter
            ),
            ExitCode::from(2)
        );
    }

    #[test]
    fn help_spellings_print_full_usage_to_stdout_and_exit_zero() {
        for spelling in ["help", "--help", "-h"] {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            assert_eq!(
                run(&[OsString::from(spelling)], &mut stdout, &mut stderr),
                ExitCode::from(0)
            );
            assert!(stderr.is_empty());
            let stdout = String::from_utf8(stdout).expect("UTF-8 stdout");
            assert!(stdout.starts_with("usage: kovenc"), "{stdout}");
            for command in ["format", "check", "build", "run"] {
                assert!(stdout.contains(&format!("kovenc {command} ")), "{stdout}");
            }
            assert!(stdout.contains("kovenc check --project <project.toml>"));
        }
    }

    #[test]
    fn global_message_format_rejects_missing_unknown_and_duplicate_values() {
        for (arguments, expected) in [
            (
                vec![OsString::from("--message-format")],
                "expected a value after `--message-format=`",
            ),
            (
                vec![OsString::from("--message-format=yaml")],
                "unknown message format yaml",
            ),
            (
                vec![
                    OsString::from("--message-format=json"),
                    OsString::from("--message-format=human"),
                ],
                "may only be specified once",
            ),
        ] {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            assert_eq!(run(&arguments, &mut stdout, &mut stderr), ExitCode::from(2));
            assert!(stdout.is_empty());
            let stderr = String::from_utf8(stderr).expect("UTF-8 stderr");
            assert!(stderr.contains(expected), "{stderr}");
            assert!(stderr.contains("--message-format=human|json"), "{stderr}");
        }
    }
}
