//! `kovenc format` 的非破坏性文件与 frontend 编排。

use std::{ffi::OsString, fs, path::PathBuf};

use lang_frontend::{
    formatting::{FormattingError, format_source},
    source::SourceMap,
};

use crate::{
    MessageFormat, diagnostic_renderer::render_diagnostics,
    machine_diagnostic_renderer::render_machine_diagnostics,
};

const USAGE: &str = "usage: kovenc format [--check] <path>\n";

pub(super) struct CommandOutput {
    pub(super) status: u8,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
}

impl CommandOutput {
    pub(super) fn usage(message: impl AsRef<str>) -> Self {
        Self::error(format!("error: {}\n{USAGE}", message.as_ref()))
    }

    pub(super) fn success(stdout: Vec<u8>) -> Self {
        Self {
            status: 0,
            stdout,
            stderr: Vec::new(),
        }
    }

    fn differs() -> Self {
        Self {
            status: 1,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }
    }

    pub(super) fn error(message: String) -> Self {
        Self {
            status: 2,
            stdout: Vec::new(),
            stderr: message.into_bytes(),
        }
    }
}

pub(super) fn execute(arguments: &[OsString], message_format: MessageFormat) -> CommandOutput {
    let first_is_option = arguments.first().is_some_and(is_option);
    let first_is_check = arguments.first().is_some_and(|arg| arg == "--check");
    let second_is_option = arguments.get(1).is_some_and(is_option);
    let (check, path) = match lang_cli_kernel::format_args::classify_format_args(
        arguments.len(),
        first_is_option,
        first_is_check,
        second_is_option,
    ) {
        lang_cli_kernel::format_args::FormatArgsDecision::FormatSingle => {
            (false, PathBuf::from(&arguments[0]))
        }
        lang_cli_kernel::format_args::FormatArgsDecision::CheckSingle => {
            (true, PathBuf::from(&arguments[1]))
        }
        lang_cli_kernel::format_args::FormatArgsDecision::UnknownOption => {
            return CommandOutput::usage(format!(
                "unknown format option {}",
                arguments[0].to_string_lossy()
            ));
        }
        lang_cli_kernel::format_args::FormatArgsDecision::ExpectedSinglePath => {
            return CommandOutput::usage("expected exactly one source path");
        }
    };

    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return CommandOutput::error(format!(
                "error: cannot read {}: {error}\n",
                path.display()
            ));
        }
    };
    let source = match String::from_utf8(bytes) {
        Ok(source) => source,
        Err(_) => {
            return CommandOutput::error(format!(
                "error: source {} is not valid UTF-8\n",
                path.display()
            ));
        }
    };

    let mut sources = SourceMap::new();
    let source_id = match sources.add_source(path.to_string_lossy(), source.clone()) {
        Ok(source_id) => source_id,
        Err(error) => {
            return CommandOutput::error(format!(
                "error: formatter source setup failed: {error}\n"
            ));
        }
    };
    let formatted = match format_source(&sources, source_id) {
        Ok(formatted) => formatted,
        Err(FormattingError::Diagnostics(diagnostics)) => {
            let rendered = match message_format {
                MessageFormat::Human => render_diagnostics(&sources, &diagnostics)
                    .map_err(|error| format!("formatter diagnostic rendering failed: {error}")),
                MessageFormat::Json => {
                    render_machine_diagnostics(&sources, &diagnostics).map_err(|error| {
                        format!("formatter machine diagnostic rendering failed: {error}")
                    })
                }
            };
            return match rendered {
                Ok(rendered) => CommandOutput::error(rendered),
                Err(error) => CommandOutput::error(format!("error: {error}\n")),
            };
        }
        Err(error) => {
            return CommandOutput::error(format!("error: formatting failed: {error}\n"));
        }
    };

    let (outcome, _) =
        lang_cli_kernel::format_args::decide_format_outcome(check, formatted == source);
    match outcome {
        lang_cli_kernel::format_args::FormatCheckOutcome::CheckClean => {
            CommandOutput::success(Vec::new())
        }
        lang_cli_kernel::format_args::FormatCheckOutcome::CheckDiffers => CommandOutput::differs(),
        lang_cli_kernel::format_args::FormatCheckOutcome::EmitFormatted => {
            CommandOutput::success(formatted.into_bytes())
        }
    }
}

fn is_option(argument: &OsString) -> bool {
    argument.to_string_lossy().starts_with('-')
}
