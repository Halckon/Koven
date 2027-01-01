//! 公开无依赖本地 project build/run 命令与产物生命周期。

use std::{
    ffi::OsString,
    fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub(crate) use lang_cli::project_preflight::parse_selector;
use lang_codegen::OptimizationProfile;

use crate::{
    MessageFormat,
    format::CommandOutput,
    linker::link_native_object,
    native_command::{RunOutput, extract_release_flag},
    project_build::{ProjectBuildError, emit_project_object_with_profile},
    unit_build::UnitBuildError,
};

const BUILD_USAGE: &str =
    "usage: kovenc build --project <project.toml> --entry <qualified-name> -o <executable>\n";
const RUN_USAGE: &str =
    "usage: kovenc run --project <project.toml> --entry <qualified-name> [-- <program-arg>...]\n";
static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// `kovenc build --project` 的正式参数形态判定；执行与 manifest 提示共用。
fn build_args_valid(arguments: &[OsString]) -> bool {
    lang_cli_kernel::project_args::classify_project_build_args(
        arguments.len(),
        arguments.first().is_some_and(|a| a == "--project"),
        arguments.get(1).is_some_and(|a| !is_option(a)),
        arguments.get(2).is_some_and(|a| a == "--entry"),
        arguments.get(3).is_some_and(|a| !is_option(a)),
        arguments.get(4).is_some_and(|a| a == "-o"),
        arguments.get(5).is_some_and(|a| !is_option(a)),
    ) == lang_cli_kernel::project_args::ProjectBuildArgsKind::Valid
}

/// `kovenc run` 以首个 `--` 分开编译器参数与程序实参。
fn split_run_arguments(arguments: &[OsString]) -> (&[OsString], &[OsString]) {
    match arguments.iter().position(|argument| argument == "--") {
        Some(separator) => (&arguments[..separator], &arguments[separator + 1..]),
        None => (arguments, &[][..]),
    }
}

/// `kovenc run --project` 的正式编译器参数形态判定（不含 `--` 之后的程序实参）。
fn run_args_valid(compiler_arguments: &[OsString]) -> bool {
    lang_cli_kernel::project_args::classify_project_run_args(
        compiler_arguments.len(),
        compiler_arguments.first().is_some_and(|a| a == "--project"),
        compiler_arguments.get(1).is_some_and(|a| !is_option(a)),
        compiler_arguments.get(2).is_some_and(|a| a == "--entry"),
        compiler_arguments.get(3).is_some_and(|a| !is_option(a)),
    ) == lang_cli_kernel::project_args::ProjectRunArgsKind::Valid
}

/// 参数确实选择项目 build 时返回将要加载的 manifest。
pub(super) fn build_manifest(arguments: &[OsString]) -> Option<OsString> {
    let (_, remaining) = extract_release_flag(arguments).ok()?;
    build_args_valid(&remaining).then(|| remaining[1].clone())
}

/// 参数确实选择项目 run 时返回将要加载的 manifest；`--` 之后的程序实参不参与。
pub(super) fn run_manifest(arguments: &[OsString]) -> Option<OsString> {
    let (compiler_arguments, _) = split_run_arguments(arguments);
    let (_, remaining) = extract_release_flag(compiler_arguments).ok()?;
    run_args_valid(&remaining).then(|| remaining[1].clone())
}

#[cfg(test)]
pub(super) fn execute_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> CommandOutput {
    let (profile, remaining) = match extract_release_flag(arguments) {
        Ok(extracted) => extracted,
        Err(message) => return usage(BUILD_USAGE, message),
    };
    execute_build_with_profile(&remaining, profile, message_format)
}

pub(super) fn execute_build_with_profile(
    arguments: &[OsString],
    profile: OptimizationProfile,
    message_format: MessageFormat,
) -> CommandOutput {
    let (manifest, selector, executable) = if build_args_valid(arguments) {
        let selector = match parse_selector(&arguments[3]) {
            Ok(selector) => selector,
            Err(message) => return usage(BUILD_USAGE, message),
        };
        (
            PathBuf::from(&arguments[1]),
            selector,
            PathBuf::from(&arguments[5]),
        )
    } else {
        return usage(
            BUILD_USAGE,
            "expected fixed `--project`, `--entry` and `-o` arguments",
        );
    };
    if manifest == executable {
        return operational("project manifest and final executable paths overlap");
    }
    if let Err(output) = require_absent_output(&executable) {
        return output;
    }
    let mut artifacts = match crate::build_artifacts::BuildArtifacts::reserve(&executable) {
        Ok(artifacts) => artifacts,
        Err(error) => return operational(format!("cannot reserve build temporaries: {error}")),
    };
    #[cfg(all(test, feature = "project-route-observation-test-support"))]
    let emitted = crate::project_route_observation::emit_object(
        &manifest,
        &selector,
        artifacts.object(),
        &executable,
        || {
            emit_project_object_with_profile(
                &manifest,
                &selector,
                artifacts.object(),
                &[artifacts.object(), artifacts.executable(), &executable],
                profile,
            )
        },
    );
    #[cfg(not(all(test, feature = "project-route-observation-test-support")))]
    let emitted = emit_project_object_with_profile(
        &manifest,
        &selector,
        artifacts.object(),
        &[artifacts.object(), artifacts.executable(), &executable],
        profile,
    );
    if let Err(error) = emitted {
        return cleanup_build_output(render_project_error(error, message_format), &mut artifacts);
    }
    #[cfg(all(test, feature = "project-route-observation-test-support"))]
    crate::project_route_observation::before_link(artifacts.object());
    if let Err(error) = link_native_object(artifacts.object(), artifacts.executable(), None) {
        return cleanup_build_output(
            operational(format!("linker failed: {error:?}")),
            &mut artifacts,
        );
    }
    #[cfg(all(test, feature = "project-route-observation-test-support"))]
    crate::project_route_observation::after_link(artifacts.object(), artifacts.executable());
    if let Err(error) = artifacts.publish(&executable) {
        return cleanup_build_output(
            operational(format!("build artifact finalization failed: {error}")),
            &mut artifacts,
        );
    }
    #[cfg(all(test, feature = "project-route-observation-test-support"))]
    crate::project_route_observation::published(&executable);
    CommandOutput::success(Vec::new())
}

#[cfg(test)]
pub(super) fn execute_run(arguments: &[OsString], message_format: MessageFormat) -> RunOutput {
    let (raw_compiler_arguments, program_arguments) = split_run_arguments(arguments);
    let (profile, compiler_arguments) = match extract_release_flag(raw_compiler_arguments) {
        Ok(extracted) => extracted,
        Err(message) => return usage(RUN_USAGE, message).into(),
    };
    execute_run_with_profile(
        &compiler_arguments,
        program_arguments,
        profile,
        message_format,
    )
}

pub(super) fn execute_run_with_profile(
    compiler_arguments: &[OsString],
    program_arguments: &[OsString],
    profile: OptimizationProfile,
    message_format: MessageFormat,
) -> RunOutput {
    let (manifest, selector) = if run_args_valid(compiler_arguments) {
        let selector = match parse_selector(&compiler_arguments[3]) {
            Ok(selector) => selector,
            Err(message) => return usage(RUN_USAGE, message).into(),
        };
        (PathBuf::from(&compiler_arguments[1]), selector)
    } else {
        return usage(
            RUN_USAGE,
            "expected fixed `--project` and `--entry` arguments",
        )
        .into();
    };
    let control = match crate::run_control::RunControl::install() {
        Ok(control) => control,
        Err(error) => return operational(format!("cannot install run control: {error}")).into(),
    };
    let mut output = (|| {
        let directory = match TemporaryDirectory::create() {
            Ok(directory) => directory,
            Err(error) => {
                return operational(format!("cannot create run temporary directory: {error}"))
                    .into();
            }
        };
        let object = directory.path().join("program.o");
        let executable = directory.path().join("program");
        if let Err(error) = emit_project_object_with_profile(
            &manifest,
            &selector,
            &object,
            &[&object, &executable],
            profile,
        ) {
            return finish_run_cleanup(
                render_project_error(error, message_format),
                directory.cleanup(),
            )
            .into();
        }
        if let Err(error) = link_native_object(&object, &executable, Some(&control)) {
            let output = match error {
                crate::linker::LinkerError::Cancelled { signal } => CommandOutput {
                    status: lang_cli_kernel::signal_exit_status::cancelled_signal_exit_code(signal),
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                },
                error => operational(format!("linker failed: {error:?}")),
            };
            return finish_run_cleanup(output, directory.cleanup()).into();
        }
        let mut output = match control.output(&executable, program_arguments) {
            Ok(crate::run_control::RunOutcome::Completed(output)) => {
                RunOutput::completed_child(output)
            }
            Ok(crate::run_control::RunOutcome::CancelledBeforeStart(signal)) => CommandOutput {
                status: lang_cli_kernel::signal_exit_status::cancelled_signal_exit_code(signal),
                stdout: Vec::new(),
                stderr: Vec::new(),
            }
            .into(),
            Err(error) => {
                operational(format!("cannot launch {}: {error}", executable.display())).into()
            }
        };
        output.response = finish_run_cleanup(output.response, directory.cleanup());
        output
    })();
    if let Err(error) = control.finish() {
        let output = &mut output.response;
        output.status =
            lang_cli_kernel::project_args::status_after_project_cleanup(output.status, false);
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

fn finish_run_cleanup(mut output: CommandOutput, cleanup: io::Result<()>) -> CommandOutput {
    if let Err(error) = cleanup {
        append_cleanup_error(&mut output, &error);
    }
    output
}

fn append_cleanup_error(output: &mut CommandOutput, error: &io::Error) {
    output.status =
        lang_cli_kernel::project_args::status_after_project_cleanup(output.status, false);
    if !output.stderr.is_empty() && !output.stderr.ends_with(b"\n") {
        output.stderr.push(b'\n');
    }
    output.stderr.extend_from_slice(
        format!("error: cannot clean run temporary directory: {error}\n").as_bytes(),
    );
}

fn is_option(argument: &OsString) -> bool {
    argument.to_string_lossy().starts_with('-')
}

fn require_absent_output(path: &Path) -> Result<(), CommandOutput> {
    let metadata = fs::symlink_metadata(path);
    let not_found = metadata
        .as_ref()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    match lang_cli_kernel::output_preflight::classify_output_preflight(
        false,
        metadata.is_ok(),
        not_found,
    ) {
        lang_cli_kernel::output_preflight::OutputPreflightDecision::Available => Ok(()),
        lang_cli_kernel::output_preflight::OutputPreflightDecision::AlreadyExists => Err(
            operational(format!("output already exists: {}", path.display())),
        ),
        lang_cli_kernel::output_preflight::OutputPreflightDecision::InspectError => {
            let error = metadata.expect_err("non-ok symlink_metadata error");
            Err(operational(format!(
                "cannot inspect output {}: {error}",
                path.display()
            )))
        }
        lang_cli_kernel::output_preflight::OutputPreflightDecision::ManifestOverlap => {
            unreachable!("manifest overlap checked before require_absent_output")
        }
    }
}

fn render_project_error(error: ProjectBuildError, message_format: MessageFormat) -> CommandOutput {
    match error {
        ProjectBuildError::Unit(UnitBuildError::FrontendDiagnostics { human, json }) => {
            CommandOutput {
                status: 1,
                stdout: Vec::new(),
                stderr: match message_format {
                    MessageFormat::Human => human.into_bytes(),
                    MessageFormat::Json => json.into_bytes(),
                },
            }
        }
        error => operational(format!("project build failed: {error}")),
    }
}

fn usage(usage: &str, message: impl AsRef<str>) -> CommandOutput {
    CommandOutput::error(format!("error: {}\n{usage}", message.as_ref()))
}

fn operational(message: impl AsRef<str>) -> CommandOutput {
    CommandOutput {
        status: 1,
        stdout: Vec::new(),
        stderr: format!("error: {}\n", message.as_ref()).into_bytes(),
    }
}

fn cleanup_build_output(
    mut output: CommandOutput,
    artifacts: &mut crate::build_artifacts::BuildArtifacts,
) -> CommandOutput {
    if let Err(error) = artifacts.cleanup() {
        output.stderr.extend_from_slice(
            format!("error: cannot clean private build staging: {error}\n").as_bytes(),
        );
    }
    output
}

pub(super) struct TemporaryDirectory(Option<PathBuf>);

impl TemporaryDirectory {
    pub(super) fn create() -> io::Result<Self> {
        Self::reserve("koven-project-run")
    }

    pub(super) fn create_single_run() -> io::Result<Self> {
        Self::reserve("koven-run")
    }

    /// PID 可能复用，只有本次成功创建的目录才归当前命令清理。
    fn reserve(prefix: &str) -> io::Result<Self> {
        let max_attempts = lang_cli_kernel::temp_dir_retry::TEMP_DIR_MAX_ATTEMPTS;
        for attempt in 0..max_attempts {
            let path = std::env::temp_dir().join(format!(
                "{prefix}-{}-{}",
                std::process::id(),
                NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
            ));
            let result = fs::DirBuilder::new().mode(0o700).create(&path);
            let already_exists = result
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists);
            match lang_cli_kernel::temp_dir_retry::classify_temp_dir_attempt(
                result.is_ok(),
                already_exists,
                attempt,
                max_attempts,
            ) {
                lang_cli_kernel::temp_dir_retry::TempDirAttemptAction::Created => {
                    return Ok(Self(Some(path)));
                }
                lang_cli_kernel::temp_dir_retry::TempDirAttemptAction::Retry => continue,
                lang_cli_kernel::temp_dir_retry::TempDirAttemptAction::Exhausted => break,
                lang_cli_kernel::temp_dir_retry::TempDirAttemptAction::PropagateError => {
                    return Err(result.expect_err("non-ok create_dir error"));
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not reserve a unique run temporary directory",
        ))
    }

    pub(super) fn path(&self) -> &Path {
        self.0.as_deref().expect("live temporary directory")
    }

    pub(super) fn cleanup(mut self) -> io::Result<()> {
        let path = self.0.take().expect("live temporary directory");
        fs::remove_dir_all(path)
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, fs, io};

    use crate::{MessageFormat, build_artifacts::BuildArtifacts, format::CommandOutput};

    use super::{
        BUILD_USAGE, RUN_USAGE, append_cleanup_error, execute_build, execute_run,
        link_native_object, parse_selector, require_absent_output, usage,
    };

    #[test]
    fn selector_accepts_only_dot_separated_koven_identifiers() {
        assert_eq!(
            parse_selector(&OsString::from("demo.tools.start")),
            Ok(vec![
                "demo".to_owned(),
                "tools".to_owned(),
                "start".to_owned()
            ])
        );
        assert_eq!(
            parse_selector(&OsString::from("start")),
            Ok(vec!["start".to_owned()])
        );
        for invalid in ["", ".start", "demo.", "demo..start", "demo.fun", "9start"] {
            assert!(
                parse_selector(&OsString::from(invalid)).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn project_usage_has_fixed_public_forms() {
        let build = usage(BUILD_USAGE, "bad build");
        assert_eq!(build.status, 2);
        assert_eq!(
            String::from_utf8(build.stderr).expect("UTF-8 build usage"),
            "error: bad build\nusage: kovenc build --project <project.toml> --entry <qualified-name> -o <executable>\n"
        );
        let run = usage(RUN_USAGE, "bad run");
        assert_eq!(run.status, 2);
        assert_eq!(
            String::from_utf8(run.stderr).expect("UTF-8 run usage"),
            "error: bad run\nusage: kovenc run --project <project.toml> --entry <qualified-name> [-- <program-arg>...]\n"
        );
    }

    #[test]
    fn project_cli_rejects_missing_duplicate_unknown_and_reordered_options() {
        let malformed_builds = [
            vec![],
            vec!["--project"],
            vec!["--project", "project.toml"],
            vec!["--project", "project.toml", "--entry"],
            vec!["--project", "project.toml", "--entry", "app.start", "-o"],
            vec!["--project", "project.toml", "--entry", "app.start"],
            vec![
                "--project",
                "project.toml",
                "--entry",
                "app.start",
                "--entry",
                "again",
                "-o",
                "program",
            ],
            vec![
                "--project",
                "project.toml",
                "--unknown",
                "app.start",
                "-o",
                "program",
            ],
            vec![
                "--entry",
                "app.start",
                "--project",
                "project.toml",
                "-o",
                "program",
            ],
            vec![
                "--project",
                "--entry",
                "--entry",
                "app.start",
                "-o",
                "program",
            ],
            vec![
                "--project",
                "--project",
                "--entry",
                "app.start",
                "-o",
                "program",
            ],
            vec![
                "--project",
                "project.toml",
                "--entry",
                "app.start",
                "-o",
                "program",
                "-o",
                "again",
            ],
            vec![
                "--project",
                "project.toml",
                "--entry",
                "app.start",
                "-o",
                "-o",
            ],
        ];
        for arguments in malformed_builds {
            let arguments = arguments
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>();
            let output = execute_build(&arguments, MessageFormat::Human);
            assert_eq!(output.status, 2, "{arguments:?}");
            assert!(
                String::from_utf8(output.stderr)
                    .expect("UTF-8 usage")
                    .contains(BUILD_USAGE)
            );
        }

        let malformed_runs = [
            vec![],
            vec!["--project"],
            vec!["--project", "project.toml", "--entry"],
            vec!["--project", "project.toml"],
            vec![
                "--project",
                "project.toml",
                "--entry",
                "app.start",
                "--entry",
                "again",
            ],
            vec!["--project", "project.toml", "--unknown", "app.start"],
            vec!["--project", "--entry", "--entry", "app.start"],
            vec!["--project", "--project", "--entry", "app.start"],
            vec!["--project", "project.toml", "--entry", "app.start", "extra"],
        ];
        for arguments in malformed_runs {
            let arguments = arguments
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>();
            let run_output = execute_run(&arguments, MessageFormat::Human);
            assert!(!run_output.child_completed, "{arguments:?}");
            let output = run_output.response;
            assert_eq!(output.status, 2, "{arguments:?}");
            assert!(
                String::from_utf8(output.stderr)
                    .expect("UTF-8 usage")
                    .contains(RUN_USAGE)
            );
        }
    }

    #[test]
    fn linker_failure_does_not_publish_and_artifact_drop_cleans_siblings() {
        let directory = std::env::temp_dir().join(format!(
            "koven-project-link-failure-test-{}-{}",
            std::process::id(),
            super::NEXT_TEMPORARY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&directory).expect("create artifact test directory");
        let final_output = directory.join("program");
        let artifacts = BuildArtifacts::reserve(&final_output).expect("reserve artifacts");
        fs::write(artifacts.object(), b"not an object").expect("seed invalid object");

        assert!(link_native_object(artifacts.object(), artifacts.executable(), None).is_err());
        drop(artifacts);
        assert!(!final_output.exists());
        assert_eq!(fs::read_dir(&directory).expect("read directory").count(), 0);

        fs::remove_dir_all(directory).expect("clean artifact test directory");
    }

    #[test]
    fn single_run_directory_is_private_and_removed_on_drop() {
        use std::os::unix::fs::PermissionsExt;
        let directory = super::TemporaryDirectory::create_single_run().unwrap();
        let path = directory.path().to_path_buf();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "group and other must have no access");
        drop(directory);
        assert!(!path.exists());
    }

    #[test]
    fn run_directory_cleanup_failure_is_observable() {
        let directory = super::TemporaryDirectory::create().expect("reserve run directory");
        let path = directory.path().to_path_buf();
        fs::remove_dir(&path).expect("remove reserved directory");
        fs::write(&path, b"not a directory").expect("inject cleanup failure");

        let error = directory
            .cleanup()
            .expect_err("remove_dir_all on a file must fail");
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory);

        fs::remove_file(path).expect("clean injected file");
    }

    #[test]
    fn cleanup_failure_preserves_program_output_and_nonzero_status() {
        let error = io::Error::other("injected cleanup failure");
        let mut success = CommandOutput {
            status: 0,
            stdout: b"stdout\n".to_vec(),
            stderr: b"stderr".to_vec(),
        };
        append_cleanup_error(&mut success, &error);
        assert_eq!(success.status, 1);
        assert_eq!(success.stdout, b"stdout\n");
        assert!(String::from_utf8_lossy(&success.stderr).starts_with("stderr\nerror:"));

        let mut failure = CommandOutput {
            status: 7,
            stdout: b"partial\n".to_vec(),
            stderr: Vec::new(),
        };
        append_cleanup_error(&mut failure, &error);
        assert_eq!(failure.status, 7);
        assert_eq!(failure.stdout, b"partial\n");
        assert!(String::from_utf8_lossy(&failure.stderr).contains("injected cleanup failure"));
    }

    #[cfg(unix)]
    #[test]
    fn output_preflight_rejects_dangling_symlinks() {
        use std::os::unix::fs::symlink;

        let directory = std::env::temp_dir().join(format!(
            "koven-project-symlink-test-{}-{}",
            std::process::id(),
            super::NEXT_TEMPORARY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&directory).expect("create symlink test directory");
        let output = directory.join("program");
        symlink(directory.join("missing"), &output).expect("create dangling symlink");
        let rejected = require_absent_output(&output).expect_err("symlink counts as existing");
        assert_eq!(rejected.status, 1);
        fs::remove_dir_all(directory).expect("clean symlink test directory");
    }
}
