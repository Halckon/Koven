//! 未使用精确导入的 QuickFix 删除逻辑（独立拆分以保持 `code_actions.rs` 精简）。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitReferenceTarget},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_unused_import_actions(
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
    if parsed.imports().is_empty() {
        return Ok(());
    }
    let import_spans: Vec<(usize, usize)> = parsed
        .imports()
        .iter()
        .map(|i| (i.span.start(), i.span.end()))
        .collect();
    let mut used_decls: BTreeSet<DeclarationId> = BTreeSet::new();
    for r in names.references() {
        if r.source_unit() != source_unit || r.span().source_id() != source_id {
            continue;
        }
        let in_import = import_spans
            .iter()
            .any(|&(s, e)| s <= r.span().start() && r.span().end() <= e);
        if in_import {
            continue;
        }
        match r.target() {
            UnitReferenceTarget::Declaration(id) => {
                used_decls.insert(*id);
            }
            UnitReferenceTarget::OverloadSet(ids) => {
                used_decls.extend(ids.iter().copied());
            }
            _ => {}
        }
    }

    for import in parsed.imports() {
        if import.wildcard_span.is_some() {
            continue;
        }
        let imp_range = span_range(sources, import.span)?;
        if !ranges_overlap(imp_range, requested_range) {
            continue;
        }
        let mut target_decls: Vec<DeclarationId> = Vec::new();
        for r in names.references() {
            if r.source_unit() == source_unit
                && r.span().source_id() == source_id
                && import.span.start() <= r.span().start()
                && r.span().end() <= import.span.end()
            {
                match r.target() {
                    UnitReferenceTarget::Declaration(id) => target_decls.push(*id),
                    UnitReferenceTarget::OverloadSet(ids) => {
                        target_decls.extend(ids.iter().copied())
                    }
                    _ => {}
                }
            }
        }
        if target_decls.is_empty() || target_decls.iter().any(|id| used_decls.contains(id)) {
            continue;
        }
        // Delete the full import line (including trailing newline when on its own line).
        let end_byte = crate::code_actions_kernel::unused_import_delete_end(
            text.as_bytes(),
            import.span.end(),
        );
        let start_pos = utf16_position(sources, source_id, import.span.start())?;
        let end_pos = utf16_position(sources, source_id, end_byte)?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(start_pos, end_pos), String::new()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Remove unused import".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}
