//! SPEC-0392 §909：`L0022`（`const` 缺失 `val` / 误写 `const var`）与 `L0077`（`companion object` 退役语法）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    parser::{Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::super::{build_single_file_edit, ranges_overlap};

const EXPECTED_VAL_AFTER_CONST_CODE: &str = "L0022";
const UNSUPPORTED_CLASS_FAMILY_FORM_CODE: &str = "L0077";

/// 为当前文档内与 `requested_range` 重叠的 `L0022` / `L0077`（仅 `companion object`）生成确定性语法迁移 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_syntax_migration_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(u8, usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        let diag_span = diag.primary_span();
        if diag_span.source_id() != source_id {
            continue;
        }
        let code = diag.code().to_string();
        match code.as_str() {
            EXPECTED_VAL_AFTER_CONST_CODE => {
                let Some((const_span, val_marker)) =
                    parsed.ast().items().iter().find_map(|(_, node)| {
                        let Item::Constant {
                            const_span,
                            val_marker,
                            ..
                        } = *node.payload()
                        else {
                            return None;
                        };
                        let item_span = node.span();
                        let marker_matches = match val_marker {
                            NameMarker::Missing(ms) => {
                                ms == diag_span || ms.start() == diag_span.start()
                            }
                            NameMarker::Error(es) => es == diag_span,
                            NameMarker::Present(_) => false,
                        };
                        (const_span.source_id() == source_id
                            && (marker_matches
                                || (item_span.start() <= diag_span.start()
                                    && diag_span.end() <= item_span.end())))
                        .then_some((const_span, val_marker))
                    })
                else {
                    continue;
                };
                let diag_range = span_range(sources, diag_span)?;
                let const_range = span_range(sources, const_span)?;
                if !ranges_overlap(diag_range, requested_range)
                    && !ranges_overlap(const_range, requested_range)
                {
                    continue;
                }

                match val_marker {
                    NameMarker::Missing(ms) if is_var_keyword_at(text, ms.start()) => {
                        let var_end = ms.start() + 3;
                        if !handled.insert((1, ms.start(), var_end)) {
                            continue;
                        }
                        let range = Range::new(
                            utf16_position(sources, source_id, ms.start())?,
                            utf16_position(sources, source_id, var_end)?,
                        );
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(range, "val".to_owned()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Replace 'var' with 'val'".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                    NameMarker::Missing(_) => {
                        if !handled.insert((0, const_span.end(), const_span.end())) {
                            continue;
                        }
                        let pos = utf16_position(sources, source_id, const_span.end())?;
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(Range::new(pos, pos), " val".to_owned()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Insert 'val' after 'const'".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                    NameMarker::Error(err_span)
                        if err_span == diag_span
                            && text.get(err_span.start()..err_span.end()) == Some("var") =>
                    {
                        if !handled.insert((1, err_span.start(), err_span.end())) {
                            continue;
                        }
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(span_range(sources, err_span)?, "val".to_owned()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Replace 'var' with 'val'".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                    _ => {}
                }
            }
            UNSUPPORTED_CLASS_FAMILY_FORM_CODE => {
                let Some((companion_span, object_span)) =
                    parsed.ast().items().iter().find_map(|(_, node)| {
                        let Item::Companion(comp) = node.payload() else {
                            return None;
                        };
                        (comp.object_span == diag_span
                            && comp.object_span.start() < comp.object_span.end()
                            && comp.companion_span.end() < comp.object_span.end())
                        .then_some((comp.companion_span, comp.object_span))
                    })
                else {
                    continue;
                };
                let diag_range = span_range(sources, diag_span)?;
                let companion_range = span_range(sources, companion_span)?;
                if !ranges_overlap(diag_range, requested_range)
                    && !ranges_overlap(companion_range, requested_range)
                {
                    continue;
                }
                let del_start = companion_span.end();
                let del_end = object_span.end();
                if !handled.insert((2, del_start, del_end)) {
                    continue;
                }
                let range = Range::new(
                    utf16_position(sources, source_id, del_start)?,
                    utf16_position(sources, source_id, del_end)?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(range, String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove 'object' from 'companion'".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            _ => {}
        }
    }

    Ok(())
}

fn is_var_keyword_at(text: &str, offset: usize) -> bool {
    let Some(rest) = text.get(offset..) else {
        return false;
    };
    let Some(after) = rest.strip_prefix("var") else {
        return false;
    };
    after
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_whitespace())
}
