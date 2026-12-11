//! 语法恢复诊断 QuickFix：`L0026`/`L0036`/`L0044`（尾随逗号）与 `L0077`（旧式 `companion object`）（SPEC-0392 §835）。

use lang_frontend::{
    parser::{Item, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::ranges_overlap;
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const UNSUPPORTED_TRAILING_COMMA_CODE: &str = "L0026";
const UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE: &str = "L0036";
const UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE: &str = "L0044";
const UNSUPPORTED_CLASS_FAMILY_FORM_CODE: &str = "L0077";

#[allow(clippy::too_many_arguments)]
pub(super) fn add_syntax_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: Option<&ParsedFile>,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let code = diag.code().to_string();
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        match code.as_str() {
            UNSUPPORTED_TRAILING_COMMA_CODE
            | UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE
            | UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE => {
                if sources.slice(diag.primary_span()) == Ok(",") {
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(diag_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove trailing comma".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            UNSUPPORTED_CLASS_FAMILY_FORM_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let matches_legacy_companion_object =
                    parsed.ast().items().iter().any(|(_, node)| {
                        matches!(
                            node.payload(),
                            Item::Companion(c)
                                if !c.object_span.is_empty() && c.object_span == diag.primary_span()
                        )
                    });
                if matches_legacy_companion_object {
                    let span = diag.primary_span();
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    let mut end = span.end();
                    // Prefer removing trailing horizontal spaces so `companion object {` -> `companion {`.
                    let mut trailing = end;
                    while trailing < bytes.len() && matches!(bytes[trailing], b' ' | b'\t') {
                        trailing += 1;
                    }
                    if trailing > end {
                        end = trailing;
                    } else {
                        while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                            start -= 1;
                        }
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove legacy 'object' keyword".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            _ => {}
        }
    }
    Ok(())
}
