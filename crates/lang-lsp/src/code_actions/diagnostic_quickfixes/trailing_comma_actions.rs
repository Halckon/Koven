//! SPEC-0392 §908：`L0026`/`L0036`/`L0044` 尾随逗号 QuickFix（`Remove trailing comma`）。

use std::collections::BTreeSet;

use lang_frontend::source::{SourceId, SourceMap};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::super::{build_single_file_edit, ranges_overlap};

const UNSUPPORTED_TRAILING_COMMA_CODE: &str = "L0026";
const UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE: &str = "L0036";
const UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE: &str = "L0044";

/// 为当前文档内与 `requested_range` 重叠的尾随逗号诊断（`L0026`/`L0036`/`L0044`）生成删除修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_trailing_comma_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        let diag_span = diag.primary_span();
        if diag_span.source_id() != source_id {
            continue;
        }
        let code = diag.code().to_string();
        if !matches!(
            code.as_str(),
            UNSUPPORTED_TRAILING_COMMA_CODE
                | UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE
                | UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE
        ) {
            continue;
        }
        if text.get(diag_span.start()..diag_span.end()) != Some(",") {
            continue;
        }
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        if !handled.insert((diag_span.start(), diag_span.end())) {
            continue;
        }

        let edit = build_single_file_edit(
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

    Ok(())
}
