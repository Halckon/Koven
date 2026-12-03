//! Syntax-only API export; parsing and declaration traversal belong to frontend.
use crate::{
    MessageFormat, diagnostic_renderer::render_diagnostics, format::CommandOutput,
    machine_diagnostic_renderer::render_machine_diagnostics,
};
use lang_frontend::{
    declaration_index::index_declarations,
    lexer::lex,
    parser::{ParameterModeMarker, parse_file},
    source::{SourceMap, Span},
};
use serde_json::{Value, json};
use std::{ffi::OsString, fs, path::Path};

pub(super) fn execute(arguments: &[OsString], format: MessageFormat) -> CommandOutput {
    match lang_cli_kernel::doc_and_source_set::classify_doc_args(
        arguments.len(),
        arguments
            .first()
            .is_some_and(|path| path.to_string_lossy().starts_with('-')),
    ) {
        lang_cli_kernel::doc_and_source_set::DocArgsKind::SourcePath => {}
        lang_cli_kernel::doc_and_source_set::DocArgsKind::ExpectedOnePath => {
            return CommandOutput::error(
                "error: expected one source path\nusage: kovenc doc <path>\n".into(),
            );
        }
        lang_cli_kernel::doc_and_source_set::DocArgsKind::UnknownOption => {
            return CommandOutput::error(
                "error: unknown doc option\nusage: kovenc doc <path>\n".into(),
            );
        }
    }
    let path = &arguments[0];
    match extract(Path::new(path), format) {
        Ok(output) => output,
        Err(error) => CommandOutput::error(format!("error: {error}\n")),
    }
}

fn extract(
    path: &Path,
    format: MessageFormat,
) -> Result<CommandOutput, Box<dyn std::error::Error>> {
    let source = fs::read_to_string(path)?;
    let mut sources = SourceMap::new();
    let id = sources.add_source(path.to_string_lossy(), source)?;
    let parsed = parse_file(&sources, &lex(&sources, id)?)?;
    if !parsed.diagnostics().is_empty() {
        let rendered = match format {
            MessageFormat::Human => render_diagnostics(&sources, parsed.diagnostics())?,
            MessageFormat::Json => render_machine_diagnostics(&sources, parsed.diagnostics())?,
        };
        return Ok(CommandOutput::error(rendered));
    }
    let index = index_declarations(&parsed)?;
    let mut functions = Vec::new();
    for function in index.functions {
        let signature = sources.span(id, function.span.start(), function.signature_end)?;
        let mut parameters = Vec::new();
        for parameter in function.parameters {
            let mode =
                lang_cli_kernel::doc_param_mode::doc_parameter_mode_label(match parameter.mode {
                    None => lang_cli_kernel::doc_param_mode::DocParameterMode::Default,
                    Some(ParameterModeMarker::Borrow(_)) => {
                        lang_cli_kernel::doc_param_mode::DocParameterMode::Borrow
                    }
                    Some(ParameterModeMarker::Own(_)) => {
                        lang_cli_kernel::doc_param_mode::DocParameterMode::Own
                    }
                    Some(ParameterModeMarker::Inout(_)) => {
                        lang_cli_kernel::doc_param_mode::DocParameterMode::Inout
                    }
                });
            parameters.push(json!({"name": sources.slice(parameter.name)?,
                "type": sources.slice(parameter.type_span)?, "mode": mode,
                "location": location(&sources, parameter.name)?}));
        }
        functions.push(json!({"name": sources.slice(function.name)?,
            "signature": sources.slice(signature)?.trim_end(),
            "location": location(&sources, function.span)?, "parameters": parameters}));
    }
    let omitted = index
        .omitted
        .into_iter()
        .map(|span| location(&sources, span))
        .collect::<Result<Vec<_>, _>>()?;
    let document = json!({"schema": "koven.api-declarations", "version": lang_cli_kernel::doc_param_mode::DOC_API_SCHEMA_VERSION,
        "guideVersion": "0.45", "compilerVersion": env!("CARGO_PKG_VERSION"),
        "validation": "syntax-only", "scope": "top-level-ordinary-functions",
        "source": path.file_name().and_then(|name| name.to_str()),
        "functions": functions, "omitted": omitted});
    let mut output = serde_json::to_vec_pretty(&document)?;
    output.push(b'\n');
    Ok(CommandOutput::success(output))
}

fn location(sources: &SourceMap, span: Span) -> Result<Value, lang_frontend::source::SourceError> {
    let position = sources.position(span.source_id(), span.start())?;
    Ok(json!({"startByte": span.start(), "endByte": span.end(),
        "line": position.line(), "column": position.column()}))
}
