//! 公开单文件 native build/run 命令编排。

use std::{ffi::OsString, io, path::PathBuf};

use lang_codegen::OptimizationProfile;

use crate::{
    MessageFormat,
    bootstrap::{BootstrapEntry, BootstrapError, BootstrapTarget, bootstrap_build_with_profile},
    format::CommandOutput,
    project_command::TemporaryDirectory,
    unit_build::UnitBuildError,
};

const BUILD_USAGE: &str = "\
usage: kovenc build <source.ko> [--source-root <dir>] [--entry <name>] -o <executable>
       kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> --lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] --out-dir <dir>\n";
const RUN_USAGE: &str =
    "usage: kovenc run <source.ko> [--source-root <dir>] [--entry <name>] [-- <program-arg>...]\n";

/// 提取至多一个独立的 `--release` 开关（忽略紧跟带值选项后的参数值）。
pub(crate) fn extract_release_flag(
    arguments: &[OsString],
) -> Result<(OptimizationProfile, Vec<OsString>), &'static str> {
    let mut release = false;
    let mut remaining = Vec::with_capacity(arguments.len());
    let mut expect_value = false;
    for argument in arguments {
        if !expect_value && argument == "--release" {
            if release {
                return Err("`--release` may only be specified once");
            }
            release = true;
            continue;
        }
        expect_value = !expect_value
            && matches!(
                argument.to_str(),
                Some("-o" | "--entry" | "--source-root" | "--project" | "--member")
            );
        remaining.push(argument.clone());
    }
    let profile = if release {
        OptimizationProfile::Release
    } else {
        OptimizationProfile::Debug
    };
    Ok((profile, remaining))
}

pub(super) struct RunOutput {
    pub(super) response: CommandOutput,
    pub(super) child_completed: bool,
}

impl RunOutput {
    pub(super) fn completed_child(output: std::process::Output) -> Self {
        Self {
            response: CommandOutput {
                status: child_exit_status(output.status),
                stdout: output.stdout,
                stderr: output.stderr,
            },
            child_completed: true,
        }
    }
}

impl From<CommandOutput> for RunOutput {
    fn from(response: CommandOutput) -> Self {
        Self {
            response,
            child_completed: false,
        }
    }
}

pub(super) fn execute_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> CommandOutput {
    if arguments.iter().any(is_library_build_flag) {
        return crate::c_library_command::execute_library_build(arguments, message_format);
    }
    let (profile, arguments) = match extract_release_flag(arguments) {
        Ok(extracted) => extracted,
        Err(message) => return usage(BUILD_USAGE, message),
    };
    if lang_cli_kernel::build_plan_args::classify_native_build_args(
        arguments.len(),
        arguments
            .first()
            .is_some_and(|argument| argument == "--project"),
        false,
        false,
        false,
        false,
        false,
    ) == lang_cli_kernel::build_plan_args::NativeBuildArgsKind::DelegateProject
    {
        return crate::project_command::execute_build_with_profile(
            &arguments,
            profile,
            message_format,
        );
    }
    let (source, source_root, entry, executable) =
        match lang_cli_kernel::native_single_build_args::classify_native_single_build_shape(
            arguments.len(),
            arguments.first().is_some_and(is_option),
            arguments
                .first()
                .is_some_and(|a| !is_unknown_option(a, &["--source-root", "--entry", "-o"])),
            arguments.get(1).is_some_and(|a| a == "--source-root"),
            arguments.get(1).is_some_and(|a| a == "--entry"),
            arguments.get(1).is_some_and(|a| a == "-o"),
            arguments.get(1).is_some_and(is_option),
            arguments.get(2).is_some_and(is_option),
            arguments.get(3).is_some_and(|a| a == "--entry"),
            arguments.get(3).is_some_and(|a| a == "-o"),
            arguments.get(3).is_some_and(is_option),
            arguments.get(4).is_some_and(is_option),
            arguments.get(5).is_some_and(|a| a == "-o"),
            arguments.get(6).is_some_and(is_option),
        ) {
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::WithRootAndEntry => {
                (
                    PathBuf::from(&arguments[0]),
                    Some(PathBuf::from(&arguments[2])),
                    Some(arguments[4].to_string_lossy()),
                    PathBuf::from(&arguments[6]),
                )
            }
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::WithRoot => (
                PathBuf::from(&arguments[0]),
                Some(PathBuf::from(&arguments[2])),
                None,
                PathBuf::from(&arguments[4]),
            ),
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::WithEntry => (
                PathBuf::from(&arguments[0]),
                None,
                Some(arguments[2].to_string_lossy()),
                PathBuf::from(&arguments[4]),
            ),
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::Minimal => (
                PathBuf::from(&arguments[0]),
                None,
                None,
                PathBuf::from(&arguments[2]),
            ),
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::UnknownOption => {
                return usage(
                    BUILD_USAGE,
                    format!("unknown build option {}", arguments[0].to_string_lossy()),
                );
            }
            lang_cli_kernel::native_single_build_args::NativeSingleBuildShape::InvalidUsage => {
                return usage(
                    BUILD_USAGE,
                    if arguments.iter().any(|argument| argument == "--source-root") {
                        "expected source, optional `--source-root <dir>`, optional `--entry <name>` and `-o <executable>`"
                    } else {
                        "expected source, optional `--entry <name>` and `-o <executable>`"
                    },
                );
            }
        };
    let mut artifacts = match crate::build_artifacts::BuildArtifacts::reserve(&executable) {
        Ok(artifacts) => artifacts,
        Err(error) => {
            return CommandOutput::error(format!(
                "error: cannot reserve build artifacts: {error}\n"
            ));
        }
    };
    let result = bootstrap_build_with_profile(
        BootstrapTarget {
            source: &source,
            source_root: source_root.as_deref(),
            entry: entry
                .as_deref()
                .map(BootstrapEntry::Explicit)
                .unwrap_or(BootstrapEntry::ConventionalMain),
            object: artifacts.object(),
            executable: artifacts.executable(),
        },
        None,
        profile,
    );
    if let Err(error) = result {
        return render_error_with_cleanup(error, message_format, artifacts.cleanup().err());
    }
    match artifacts.publish(&executable) {
        Ok(()) => CommandOutput::success(Vec::new()),
        Err(error) => {
            let detail = match artifacts.cleanup() {
                Ok(()) => error.to_string(),
                Err(cleanup) => format!("{error}; build staging cleanup failed: {cleanup}"),
            };
            CommandOutput::error(format!(
                "error: build artifact finalization failed: {detail}\n"
            ))
        }
    }
}

pub(super) fn execute_run(arguments: &[OsString], message_format: MessageFormat) -> RunOutput {
    let separator = arguments.iter().position(|argument| argument == "--");
    let (raw_compiler_arguments, program_arguments) = match separator {
        Some(separator) => (&arguments[..separator], &arguments[separator + 1..]),
        None => (arguments, &[][..]),
    };
    let (profile, compiler_arguments) = match extract_release_flag(raw_compiler_arguments) {
        Ok(extracted) => extracted,
        Err(message) => return usage(RUN_USAGE, message).into(),
    };
    if lang_cli_kernel::build_plan_args::classify_native_run_args(
        compiler_arguments.len(),
        compiler_arguments
            .first()
            .is_some_and(|argument| argument == "--project"),
        false,
        false,
        false,
        false,
        false,
    ) == lang_cli_kernel::build_plan_args::NativeRunArgsKind::DelegateProject
    {
        return crate::project_command::execute_run_with_profile(
            &compiler_arguments,
            program_arguments,
            profile,
            message_format,
        );
    }
    let (source, source_root, entry) =
        match lang_cli_kernel::native_single_run_args::classify_native_single_run_shape(
            compiler_arguments.len(),
            compiler_arguments.first().is_some_and(is_option),
            compiler_arguments
                .first()
                .is_some_and(|a| !is_unknown_option(a, &["--source-root", "--entry"])),
            compiler_arguments
                .get(1)
                .is_some_and(|a| a == "--source-root"),
            compiler_arguments.get(1).is_some_and(|a| a == "--entry"),
            compiler_arguments.get(2).is_some_and(is_option),
            compiler_arguments.get(3).is_some_and(|a| a == "--entry"),
            compiler_arguments.get(4).is_some_and(is_option),
        ) {
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::WithRootAndEntry => (
                PathBuf::from(&compiler_arguments[0]),
                Some(PathBuf::from(&compiler_arguments[2])),
                Some(compiler_arguments[4].to_string_lossy()),
            ),
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::WithRoot => (
                PathBuf::from(&compiler_arguments[0]),
                Some(PathBuf::from(&compiler_arguments[2])),
                None,
            ),
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::WithEntry => (
                PathBuf::from(&compiler_arguments[0]),
                None,
                Some(compiler_arguments[2].to_string_lossy()),
            ),
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::Minimal => {
                (PathBuf::from(&compiler_arguments[0]), None, None)
            }
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::UnknownOption => {
                return usage(
                    RUN_USAGE,
                    format!(
                        "unknown run option {}",
                        compiler_arguments[0].to_string_lossy()
                    ),
                )
                .into();
            }
            lang_cli_kernel::native_single_run_args::NativeSingleRunShape::InvalidUsage => {
                return usage(
                    RUN_USAGE,
                    if compiler_arguments
                        .iter()
                        .any(|argument| argument == "--source-root")
                    {
                        "expected source, optional `--source-root <dir>` and optional `--entry <name>`"
                    } else {
                        "expected source and optional `--entry <name>`"
                    },
                )
                .into();
            }
        };
    let control = match crate::run_control::RunControl::install() {
        Ok(control) => control,
        Err(error) => {
            return CommandOutput::error(format!("error: cannot install run control: {error}\n"))
                .into();
        }
    };
    let mut output = (|| {
        let directory = match TemporaryDirectory::create_single_run() {
            Ok(directory) => directory,
            Err(error) => {
                return CommandOutput::error(format!(
                    "error: cannot create run temporary directory: {error}\n"
                ))
                .into();
            }
        };
        let object = directory.path().join("program.o");
        let executable = directory.path().join("program");
        if let Err(error) = bootstrap_build_with_profile(
            BootstrapTarget {
                source: &source,
                source_root: source_root.as_deref(),
                entry: entry
                    .as_deref()
                    .map(BootstrapEntry::Explicit)
                    .unwrap_or(BootstrapEntry::ConventionalMain),
                object: &object,
                executable: &executable,
            },
            Some(&control),
            profile,
        ) {
            let output = match error {
                BootstrapError::Linker(crate::linker::LinkerError::Cancelled { signal }) => {
                    CommandOutput {
                        status: (128 + signal) as u8,
                        stdout: Vec::new(),
                        stderr: Vec::new(),
                    }
                }
                error => render_error(error, message_format),
            };
            return finish_run_cleanup(output, directory.cleanup()).into();
        }
        let mut output = match control.output(&executable, program_arguments) {
            Ok(crate::run_control::RunOutcome::Completed(output)) => {
                RunOutput::completed_child(output)
            }
            Ok(crate::run_control::RunOutcome::CancelledBeforeStart(signal)) => CommandOutput {
                status: (128 + signal) as u8,
                stdout: Vec::new(),
                stderr: Vec::new(),
            }
            .into(),
            Err(error) => CommandOutput::error(format!(
                "error: cannot launch {}: {error}\n",
                executable.display()
            ))
            .into(),
        };
        output.response = finish_run_cleanup(output.response, directory.cleanup());
        output
    })();
    if let Err(error) = control.finish() {
        let output = &mut output.response;
        output.status =
            lang_cli_kernel::native_args::status_after_run_cleanup(output.status, false);
        if lang_cli_kernel::stderr_newline_join::needs_trailing_newline_before_append(
            output.stderr.len(),
            output.stderr.ends_with(b"\n"),
        ) {
            output.stderr.push(b'\n');
        }
        output.stderr.extend_from_slice(
            format!("error: cannot restore run signal state: {error}\n").as_bytes(),
        );
    }
    output
}

/// 清理失败不能丢弃程序输出或覆盖已有非零退出状态。
fn finish_run_cleanup(mut output: CommandOutput, cleanup: io::Result<()>) -> CommandOutput {
    if let Err(error) = cleanup {
        output.status =
            lang_cli_kernel::native_args::status_after_run_cleanup(output.status, false);
        if lang_cli_kernel::stderr_newline_join::needs_trailing_newline_before_append(
            output.stderr.len(),
            output.stderr.ends_with(b"\n"),
        ) {
            output.stderr.push(b'\n');
        }
        output.stderr.extend_from_slice(
            format!("error: cannot clean run temporary directory: {error}\n").as_bytes(),
        );
    }
    output
}

/// `kovenc run` exit status for the finished program (Guide v0.46 D9): its own exit code,
/// or `128 + signal` when a signal such as SIGABRT ended it, like a POSIX shell.
pub(super) fn child_exit_status(status: std::process::ExitStatus) -> u8 {
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    };
    #[cfg(not(unix))]
    let signal = None;
    lang_cli_kernel::native_args::child_exit_status_from_raw(status.code(), signal)
}

fn render_error(error: BootstrapError, message_format: MessageFormat) -> CommandOutput {
    match error {
        // 与 project 和 `check` 相同：frontend 诊断退出 1，usage/operational 保持 2。
        BootstrapError::Unit(UnitBuildError::FrontendDiagnostics { human, json }) => {
            let rendered = match message_format {
                MessageFormat::Human => human,
                MessageFormat::Json => json,
            };
            CommandOutput {
                status: lang_cli_kernel::build_cleanup_exit_status::BUILD_DIAGNOSTICS_EXIT_CODE,
                stdout: Vec::new(),
                stderr: rendered.into_bytes(),
            }
        }
        error => CommandOutput::error(format!("error: native build failed: {error}\n")),
    }
}

fn usage(usage: &str, message: impl AsRef<str>) -> CommandOutput {
    CommandOutput::error(format!("error: {}\n{usage}", message.as_ref()))
}

fn is_option(argument: &OsString) -> bool {
    argument.to_string_lossy().starts_with('-')
}

fn is_library_build_flag(argument: &OsString) -> bool {
    const LIBRARY_FLAGS: [&str; 7] = [
        "--c-library",
        "--emit-pkg-config",
        "--lib-kind",
        "--lib-name",
        "--export",
        "--header-name",
        "--out-dir",
    ];
    let lossy = argument.to_string_lossy();
    LIBRARY_FLAGS.iter().any(|flag| {
        lossy == *flag
            || lossy
                .strip_prefix(flag)
                .is_some_and(|rest| rest.starts_with('='))
    })
}

fn is_unknown_option(argument: &OsString, known: &[&str]) -> bool {
    is_option(argument) && !known.iter().any(|known| argument == known)
}

/// 保留原始诊断协议，清理失败仅追加 operational error 并使退出状态为失败。
fn render_error_with_cleanup(
    error: BootstrapError,
    message_format: MessageFormat,
    cleanup: Option<io::Error>,
) -> CommandOutput {
    let mut output = render_error(error, message_format);
    output.status = lang_cli_kernel::build_cleanup_exit_status::status_after_build_cleanup(
        output.status,
        cleanup.is_some(),
    );
    if let Some(cleanup) = cleanup {
        output.stderr.extend_from_slice(
            format!("error: build staging cleanup failed: {cleanup}\n").as_bytes(),
        );
    }
    output
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;

    #[test]
    fn cleanup_failure_preserves_original_json_diagnostics() {
        let json = "{\"code\":\"L0001\"}\n";
        let output = render_error_with_cleanup(
            BootstrapError::Unit(UnitBuildError::FrontendDiagnostics {
                human: "human diagnostic\n".to_owned(),
                json: json.to_owned(),
            }),
            MessageFormat::Json,
            Some(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "cleanup denied",
            )),
        );
        assert_eq!(output.status, 2);
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostics");
        assert!(stderr.starts_with(json));
        assert!(!stderr.contains("human diagnostic"));
        assert!(stderr.contains("cleanup denied"));
    }
}

#[cfg(test)]
mod run_cleanup_tests {
    use super::*;

    #[test]
    fn cleanup_failure_retains_child_output_and_nonzero_exit() {
        let output = finish_run_cleanup(
            CommandOutput {
                status: 7,
                stdout: b"child stdout".to_vec(),
                stderr: b"child stderr".to_vec(),
            },
            Err(io::Error::other("cleanup fault")),
        );
        assert_eq!(output.status, 7);
        assert_eq!(output.stdout, b"child stdout");
        assert_eq!(
            output.stderr,
            b"child stderr\nerror: cannot clean run temporary directory: cleanup fault\n"
        );
    }

    #[test]
    fn cleanup_failure_turns_success_into_operational_failure() {
        let output = finish_run_cleanup(
            CommandOutput::success(b"result".to_vec()),
            Err(io::Error::other("cleanup fault")),
        );
        assert_eq!(output.status, 2);
        assert_eq!(output.stdout, b"result");
    }

    #[test]
    fn extract_release_flag_handles_single_duplicate_and_option_values() {
        let args = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();

        let (profile, rest) = extract_release_flag(&args(&["main.ko", "-o", "app"])).unwrap();
        assert_eq!(profile, OptimizationProfile::Debug);
        assert_eq!(rest, args(&["main.ko", "-o", "app"]));

        let (profile, rest) =
            extract_release_flag(&args(&["main.ko", "--release", "-o", "app"])).unwrap();
        assert_eq!(profile, OptimizationProfile::Release);
        assert_eq!(rest, args(&["main.ko", "-o", "app"]));

        let (profile, rest) = extract_release_flag(&args(&[
            "--release",
            "--project",
            "project.toml",
            "--entry",
            "app.main",
            "-o",
            "app",
        ]))
        .unwrap();
        assert_eq!(profile, OptimizationProfile::Release);
        assert_eq!(
            rest,
            args(&[
                "--project",
                "project.toml",
                "--entry",
                "app.main",
                "-o",
                "app"
            ])
        );

        let (profile, rest) = extract_release_flag(&args(&["main.ko", "-o", "--release"])).unwrap();
        assert_eq!(profile, OptimizationProfile::Debug);
        assert_eq!(rest, args(&["main.ko", "-o", "--release"]));

        assert!(extract_release_flag(&args(&["--release", "main.ko", "--release"])).is_err());
    }
}
