//! SPEC-0392 §899：`L0146`（package 声明与逻辑路径不匹配）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

use super::super::{build_single_file_edit, ranges_overlap};

/// 针对 `L0146` 提供更新、补充或移除 `package` 声明的确定性 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_package_path_l0146_quickfixes(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    for mismatch in names.index().package_path_mismatches() {
        if mismatch.source_unit() != source_unit {
            continue;
        }
        let primary = mismatch.primary_span();
        if primary.source_id() != source_id {
            continue;
        }
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        if !handled.insert((primary.start(), primary.end())) {
            continue;
        }

        let expected = mismatch.expected();
        if expected.is_default() {
            let Some(pkg) = parsed.package() else {
                continue;
            };
            let remove_range = directive_removal_range(sources, source_id, text, pkg.span)?;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(remove_range, String::new()),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove package directive".to_owned(),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
            continue;
        }

        let expected_pkg = expected.segments().join(".");
        if let Some(pkg) = parsed.package() {
            let replace_range = span_range(sources, pkg.span)?;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(replace_range, format!("package {expected_pkg}")),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Update package directive to '{expected_pkg}'"),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        } else {
            let suffix = if text.is_empty() || text.starts_with('\n') || text.starts_with("\r\n") {
                nl
            } else {
                // Insert a blank line between the new package header and the first declaration.
                if nl == "\r\n" { "\r\n\r\n" } else { "\n\n" }
            };
            let pos = Position::new(0, 0);
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(
                    Range::new(pos, pos),
                    format!("package {expected_pkg}{suffix}"),
                ),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Add 'package {expected_pkg}'"),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }

    Ok(())
}

fn directive_removal_range(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    span: lang_frontend::source::Span,
) -> Result<Range, PositionMappingError> {
    let bytes = text.as_bytes();
    let mut start = span.start();
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    if text[line_start..start]
        .bytes()
        .all(|b| matches!(b, b' ' | b'\t'))
    {
        start = line_start;
    }

    let mut end = span.end();
    if end < bytes.len() && bytes[end] == b';' {
        end += 1;
    }
    while end < bytes.len() && matches!(bytes[end], b' ' | b'\t') {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'\r' {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'\n' {
        end += 1;
        // Consume one extra blank separator line right after the removed package header.
        if end < bytes.len()
            && bytes[end] == b'\r'
            && end + 1 < bytes.len()
            && bytes[end + 1] == b'\n'
        {
            end += 2;
        } else if end < bytes.len() && bytes[end] == b'\n' {
            end += 1;
        }
    }

    Ok(Range::new(
        utf16_position(sources, source_id, start)?,
        utf16_position(sources, source_id, end)?,
    ))
}
