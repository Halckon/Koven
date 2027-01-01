//! `kovenc` 编译器命令行入口。

mod bootstrap;
#[cfg(test)]
mod bootstrap_tests;
#[cfg(all(test, feature = "project-route-observation-test-support"))]
mod frozen_project_routes;

mod build_artifacts;
mod c_library_command;
mod check_command;
mod diagnostic_renderer;
mod doc;
mod format;
mod linker;
mod machine_diagnostic_renderer;
mod native_command;
mod ownership_shadow;
use lang_cli::project;
mod project_build;
mod project_command;
#[cfg(all(test, feature = "project-route-observation-test-support"))]
mod project_route_observation;
mod run_control;
mod source_set;
mod standard_sources;
mod test_command;
mod unit_build;
mod workspace_command;

use std::{ffi::OsString, io::Write, process::ExitCode};

use format::CommandOutput;

const GLOBAL_USAGE: &str = "usage: kovenc [--message-format=human|json] <format|check|build|run|test|doc|source-set|help> ...\n";
const HELP: &str = "\
usage: kovenc [--message-format=human|json] <command> ...

commands:
  kovenc format [--check] <path>
  kovenc check <source.ko> [--source-root <dir>]
  kovenc check --project <project.toml>
  kovenc check --workspace <project.toml> [--member <name>]
  kovenc build <source.ko> [--source-root <dir>] [--entry <name>] [--release] -o <executable>
  kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> --lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] [--emit-pkg-config] --out-dir <dir>
  kovenc build --project <project.toml> --entry <qualified-name> [--release] -o <executable>
  kovenc build --project <project.toml> --c-library [--lib-kind <static|shared>] [--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]
  kovenc build --project <project.toml> --lib-kind <static|shared> --lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] [--emit-pkg-config] --out-dir <dir>
  kovenc build --workspace <project.toml> --member <name> --entry <qualified-name> [--release] -o <executable>
  kovenc build --workspace <project.toml> --member <name> --c-library [--lib-kind <static|shared>] [--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]
  kovenc build --workspace <project.toml> --member <name> --lib-kind <static|shared> --lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] [--emit-pkg-config] --out-dir <dir>
  kovenc run <source.ko> [--source-root <dir>] [--entry <name>] [--release] [-- <program-arg>...]
  kovenc run --project <project.toml> --entry <qualified-name> [--release] [-- <program-arg>...]
  kovenc run --workspace <project.toml> --member <name> --entry <qualified-name> [--release] [-- <program-arg>...]
  kovenc test --workspace <project.toml> --member <name> [--filter <text>] [--list] [--test-timeout <seconds>]
  kovenc test --project <project.toml> [--filter <text>] [--list] [--test-timeout <seconds>]
  kovenc doc <path>
  kovenc source-set --project <project.toml> [--graph]
  kovenc source-set --workspace <project.toml> [--member <name>] --graph
  kovenc help | --help | -h

`--message-format` selects human diagnostics or JSON Lines on stderr.
`source-set --workspace` defaults to the root project or, for a pure workspace,
the first member in ascending project name order.
For test, json also writes test events and a summary to stdout.
`check` runs every frontend check used by `build` without selecting an entry or
generating code: exit 0 when clean, 1 with diagnostics, 2 on usage or operational errors.
";

#[derive(Clone, Copy)]
enum MessageFormat {
    Human,
    Json,
}

/// 编译管线工作线程的栈预留（SPEC-0911）。所有权数据流与 drop planner 的递归深度随源码嵌套
/// 线性增长；parser 预算（1024 单位）内最深的合法嵌套在 release 下也超过 8 MiB 主线程栈，
/// debug 下超过 32 MiB。这里只预留虚拟地址，页面按实际触及提交。
const COMPILER_STACK_SIZE: usize = 256 * 1024 * 1024;

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let worker = std::thread::Builder::new()
        .name("kovenc".to_owned())
        .stack_size(COMPILER_STACK_SIZE)
        .spawn(move || {
            let mut stdout = std::io::stdout().lock();
            let mut stderr = std::io::stderr().lock();
            run(&arguments, &mut stdout, &mut stderr)
        });
    match worker {
        Ok(worker) => worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(error) => {
            eprintln!("error: kovenc could not start its compiler thread: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(arguments: &[OsString], stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let (message_format, arguments) = match parse_global_options(arguments) {
        Ok(parsed) => parsed,
        Err(output) => return write_output(output, stdout, stderr),
    };
    let rest = arguments.get(1..).unwrap_or(&[]);
    let route = lang_cli_kernel::subcommand_dispatch::classify_subcommand(
        arguments.first().and_then(|command| command.to_str()),
    );
    use lang_cli_kernel::subcommand_dispatch::SubcommandRoute::{
        Build, Check, Run, SourceSet, Test,
    };
    let selected;
    let rest = if matches!(route, Check | Build | Run | SourceSet | Test)
        && rest
            .first()
            .is_some_and(|s| s == "--workspace" || s.to_string_lossy().starts_with("--workspace="))
    {
        match workspace_command::select(route, rest, message_format, stderr) {
            Ok(workspace_command::Selection::Project(args)) => {
                selected = args;
                &selected
            }
            Ok(workspace_command::Selection::Checked(output)) | Err(output) => {
                return write_output(output, stdout, stderr);
            }
        }
    } else {
        rest
    };
    warn_missing_language_version(route, message_format, rest, stderr);
    let output = match route {
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Help => {
            let help = HELP.as_bytes().to_vec();
            CommandOutput::success(help)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::SourceSet => {
            source_set::execute(rest)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Doc => {
            doc::execute(rest, message_format)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Format => {
            format::execute(rest, message_format)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Check => {
            check_command::execute(rest, message_format)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Build => {
            native_command::execute_build(rest, message_format)
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Run => {
            let native_command::RunOutput {
                response,
                child_completed,
            } = native_command::execute_run(rest, message_format);
            if child_completed {
                return forward_child_output(response, stdout, stderr);
            }
            response
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Test => {
            return test_command::execute(rest, message_format, stdout, stderr);
        }
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Unknown => global_usage(format!(
            "unknown command {}; expected `format`, `check`, `build`, `run`, `test`, `doc`, `source-set` or `help`",
            arguments[0].to_string_lossy()
        )),
        lang_cli_kernel::subcommand_dispatch::SubcommandRoute::Missing => {
            if let Some(command) = arguments.first() {
                global_usage(format!(
                    "unknown command {}; expected `format`, `check`, `build`, `run`, `test`, `doc`, `source-set` or `help`",
                    command.to_string_lossy()
                ))
            } else {
                global_usage(
                    "expected `format`, `check`, `build`, `run`, `test`, `doc`, `source-set` or `help` command",
                )
            }
        }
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

/// ADR-0044：`check`/`build`/`run --project` 在人类可读格式下，manifest 缺少语言版本时先提示一行。
fn warn_missing_language_version(
    route: lang_cli_kernel::subcommand_dispatch::SubcommandRoute,
    message_format: MessageFormat,
    rest: &[OsString],
    stderr: &mut dyn Write,
) {
    use lang_cli_kernel::subcommand_dispatch::SubcommandRoute;
    if !matches!(message_format, MessageFormat::Human) {
        return;
    }
    // 与各命令的正式参数解析共用判定：只有确实加载项目时才读取 manifest，
    // `run` 中 `--` 之后的程序实参永不参与。
    let manifest = match route {
        SubcommandRoute::Check => check_command::project_manifest(rest).cloned(),
        SubcommandRoute::Build => project_command::build_manifest(rest),
        SubcommandRoute::Run => project_command::run_manifest(rest),
        _ => None,
    };
    let Some(manifest) = manifest else {
        return;
    };
    if let Some(warning) =
        project::missing_language_version_warning(std::path::Path::new(&manifest))
    {
        let _ = stderr.write_all(warning.as_bytes());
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
            "error: expected `format`, `check`, `build`, `run`, `test`, `doc`, `source-set` or `help` command\n\
             usage: kovenc [--message-format=human|json] <format|check|build|run|test|doc|source-set|help> ...\n"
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
