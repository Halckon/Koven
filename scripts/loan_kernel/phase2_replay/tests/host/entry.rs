//! 入口模式用真实文件路径校验用户包，仅把当前基线的标准 Result 源授权给前端。
use super::message;
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_parsed_unit_names},
    diagnostic::ordered_diagnostics,
    lexer::lex,
    name_resolution::{NameEnvironment, package_path_mismatch_diagnostic},
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
};
use std::path::Path;

const RESULT: &str = include_str!("../../../../../crates/lang-std/koven/core/result.ko");

fn parse(sources: &SourceMap, id: SourceId) -> Result<ParsedFile, String> {
    let tokens = lex(sources, id).map_err(message)?;
    parse_file(sources, &tokens).map_err(message)
}

/// 只比较真实输入路径的包与文件名尾部；根目录从不进入诊断或源码身份。
fn logical_path(sources: &SourceMap, parsed: &ParsedFile, path: &Path) -> Result<String, String> {
    path.to_str().ok_or("source path must be UTF-8")?;
    if let Some(file) = path.file_name().and_then(|file| file.to_str()) {
        let mut segments = Vec::new();
        if let Some(package) = parsed.package() {
            for segment in &package.segments {
                segments.push(sources.slice(segment.span).map_err(message)?);
            }
        }
        segments.push(file);
        let logical = segments.join("/");
        if path.ends_with(&logical) {
            return Ok(logical);
        }
    }
    let span = match parsed.package() {
        Some(package) => package.span,
        None => sources.span(parsed.source_id(), 0, 0).map_err(message)?,
    };
    let diagnostic = package_path_mismatch_diagnostic(sources, span).map_err(message)?;
    let mut diagnostics = parsed.diagnostics().to_vec();
    diagnostics.push(diagnostic);
    let ordered = ordered_diagnostics(sources, &diagnostics).map_err(message)?;
    Err(format!("source diagnostics: {ordered:?}"))
}

pub(super) fn snapshot(
    mut sources: SourceMap,
    user: SourceId,
    path: &Path,
    mut names: NameEnvironment,
) -> Result<UnitNameSnapshot, String> {
    let parsed = parse(&sources, user)?;
    if !parsed.initial_package_header_is_complete() {
        return Err(format!("syntax diagnostics: {:?}", parsed.diagnostics()));
    }
    let user_input =
        UnitSourceDescriptor::new("single", logical_path(&sources, &parsed, path)?, user);
    let result = sources
        .add_source("koven-std/koven/core/result.ko", RESULT)
        .map_err(message)?;
    names
        .authorize_builtin_source(&sources, result)
        .map_err(message)?;
    let result_input = UnitSourceDescriptor::new("koven-std", "koven/core/result.ko", result);
    let result_ast = parse(&sources, result)?;
    analyze_parsed_unit_names(
        sources,
        vec![(user_input, parsed), (result_input, result_ast)],
        names,
    )
    .map_err(message)
}
