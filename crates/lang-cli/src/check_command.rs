//! `kovenc check`：只运行 build/run 共用的 frontend gate，不选择入口、不生成 object 或链接。
//!
//! 退出码：0 无诊断；1 frontend 诊断（与 build 相同的 human/JSON Lines 渲染）；
//! 2 usage 或 operational 错误。

use std::{ffi::OsString, path::Path};

use crate::{
    MessageFormat,
    bootstrap::{BootstrapError, prepare_single_source},
    format::CommandOutput,
    project_build::{ProjectBuildError, prepare_project_unit},
    unit_build::{UnitBuildError, check_project_unit_frontend, check_single_unit_frontend},
};

const CHECK_USAGE: &str = "usage: kovenc check <source.ko> [--source-root <dir>]\n       kovenc check --project <project.toml>\n";

enum CheckFailure {
    Diagnostics { human: String, json: String },
    Operational(String),
}

/// `kovenc check` 的正式参数分类；执行与 manifest 提示共用同一判定。
fn classify(arguments: &[OsString]) -> lang_cli_kernel::check_args::CheckArgsDecision {
    lang_cli_kernel::check_args::classify_check_args(
        arguments.len(),
        arguments.first().is_some_and(is_option),
        arguments.first().is_some_and(|arg| arg == "--project"),
        arguments.first().is_some_and(|arg| arg == "--source-root"),
        arguments.get(1).is_some_and(is_option),
        arguments.get(1).is_some_and(|arg| arg == "--source-root"),
        arguments.get(2).is_some_and(is_option),
    )
}

/// 参数确实选择项目形态时返回将要加载的 manifest。
pub(super) fn project_manifest(arguments: &[OsString]) -> Option<&OsString> {
    (classify(arguments) == lang_cli_kernel::check_args::CheckArgsDecision::ProjectManifest)
        .then(|| &arguments[1])
}

pub(super) fn execute(arguments: &[OsString], message_format: MessageFormat) -> CommandOutput {
    let result = match classify(arguments) {
        lang_cli_kernel::check_args::CheckArgsDecision::ProjectManifest => {
            check_project(Path::new(&arguments[1]), false)
        }
        lang_cli_kernel::check_args::CheckArgsDecision::SingleSource => {
            check_single(Path::new(&arguments[0]), None)
        }
        lang_cli_kernel::check_args::CheckArgsDecision::SingleSourceWithRoot => {
            check_single(Path::new(&arguments[0]), Some(Path::new(&arguments[2])))
        }
        lang_cli_kernel::check_args::CheckArgsDecision::UnknownOption => {
            return usage(format!(
                "unknown check option {}",
                arguments[0].to_string_lossy()
            ));
        }
        lang_cli_kernel::check_args::CheckArgsDecision::InvalidUsage => {
            return usage(
                "expected source and optional `--source-root <dir>`, or `--project <project.toml>`",
            );
        }
    };
    render(result, message_format)
}

pub(super) fn check_workspace_member(manifest: &Path, format: MessageFormat) -> CommandOutput {
    render(check_project(manifest, true), format)
}

fn render(result: Result<(), CheckFailure>, message_format: MessageFormat) -> CommandOutput {
    match result {
        Ok(()) => CommandOutput::success(Vec::new()),
        Err(CheckFailure::Diagnostics { human, json }) => CommandOutput {
            status: lang_cli_kernel::check_args::check_exit_code(
                lang_cli_kernel::check_args::CheckOutcomeKind::Diagnostics,
            ),
            stdout: Vec::new(),
            stderr: match message_format {
                MessageFormat::Human => human.into_bytes(),
                MessageFormat::Json => json.into_bytes(),
            },
        },
        Err(CheckFailure::Operational(message)) => {
            CommandOutput::error(format!("error: check failed: {message}\n"))
        }
    }
}

fn check_single(source: &Path, source_root: Option<&Path>) -> Result<(), CheckFailure> {
    let prepared = prepare_single_source(source, source_root).map_err(single_failure)?;
    check_single_unit_frontend(&prepared.snapshot, &prepared.types, prepared.source)
        .map(|_| ())
        .map_err(unit_failure)
}

fn check_project(manifest: &Path, qualify_source_names: bool) -> Result<(), CheckFailure> {
    let prepared =
        prepare_project_unit(manifest, &[], qualify_source_names).map_err(project_failure)?;
    check_project_unit_frontend(
        &prepared.snapshot,
        &prepared.types,
        prepared.resource_sources.as_ref(),
    )
    .map(|_| ())
    .map_err(unit_failure)
}

fn single_failure(error: BootstrapError) -> CheckFailure {
    match error {
        BootstrapError::Unit(error) => unit_failure(error),
        error => CheckFailure::Operational(error.to_string()),
    }
}

fn project_failure(error: ProjectBuildError) -> CheckFailure {
    match error {
        ProjectBuildError::Unit(error) => unit_failure(error),
        error => CheckFailure::Operational(error.to_string()),
    }
}

fn unit_failure(error: UnitBuildError) -> CheckFailure {
    match error {
        UnitBuildError::FrontendDiagnostics { human, json } => {
            CheckFailure::Diagnostics { human, json }
        }
        error => CheckFailure::Operational(error.to_string()),
    }
}

fn usage(message: impl AsRef<str>) -> CommandOutput {
    CommandOutput::error(format!("error: {}\n{CHECK_USAGE}", message.as_ref()))
}

fn is_option(argument: &OsString) -> bool {
    argument.to_string_lossy().starts_with('-')
}
