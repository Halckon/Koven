//! 未使用精确导入的 QuickFix 删除逻辑（独立拆分以保持 `code_actions.rs` 精简）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitReferenceTarget},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::non_trivia_tokens_through,
};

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
    let tokens = non_trivia_tokens_through(sources, source_id, text.len());
    let mut used_bare_bindings: BTreeSet<(DeclarationId, &str)> = BTreeSet::new();
    for r in names.references() {
        if r.source_unit() != source_unit || r.span().source_id() != source_id {
            continue;
        }
        let span = r.span();
        let in_import = import_spans
            .iter()
            .any(|&(s, e)| s <= span.start() && span.end() <= e);
        if in_import || span.end() > text.len() {
            continue;
        }
        let idx = tokens.partition_point(|t| t.span().start() < span.start());
        let preceded_by_dot = idx > 0
            && matches!(
                tokens[idx - 1].kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
            );
        if preceded_by_dot {
            continue;
        }
        let spelling = &text[span.start()..span.end()];
        match r.target() {
            UnitReferenceTarget::Declaration(id) => {
                used_bare_bindings.insert((*id, spelling));
            }
            UnitReferenceTarget::OverloadSet(ids) => {
                for id in ids {
                    used_bare_bindings.insert((*id, spelling));
                }
            }
            _ => {}
        }
    }

    let mut claimed_used_bindings: BTreeSet<(Vec<DeclarationId>, &str)> = BTreeSet::new();
    for import in parsed.imports() {
        if import.wildcard_span.is_some() {
            continue;
        }
        let bound_name = import
            .alias
            .and_then(|a| {
                (!a.name_span.is_empty() && a.name_span.end() <= text.len())
                    .then_some(&text[a.name_span.start()..a.name_span.end()])
            })
            .or_else(|| {
                import.segments.last().and_then(|s| {
                    (s.span.start() <= s.span.end() && s.span.end() <= text.len())
                        .then_some(&text[s.span.start()..s.span.end()])
                })
            });
        let Some(bound_name) = bound_name else {
            continue;
        };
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
        if target_decls.is_empty() {
            continue;
        }
        target_decls.sort_unstable();
        target_decls.dedup();
        let is_used = target_decls
            .iter()
            .any(|id| used_bare_bindings.contains(&(*id, bound_name)));
        if is_used && claimed_used_bindings.insert((target_decls, bound_name)) {
            continue;
        }
        let imp_range = span_range(sources, import.span)?;
        if !ranges_overlap(imp_range, requested_range) {
            continue;
        }
        // Delete the full import line (including trailing `;`, leading indentation, and trailing newline when on its own line).
        let bytes = text.as_bytes();
        let mut start_byte = import.span.start();
        let mut after_import = import.span.end();
        let mut semi_scan = after_import;
        while semi_scan < bytes.len() && matches!(bytes[semi_scan], b' ' | b'\t') {
            semi_scan += 1;
        }
        if semi_scan < bytes.len() && bytes[semi_scan] == b';' {
            after_import = semi_scan + 1;
        }
        let end_byte = crate::code_actions_kernel::unused_import_delete_end(bytes, after_import);
        let line_start = text[..start_byte].rfind(['\n', '\r']).map_or(0, |i| i + 1);
        let only_ws_before = bytes[line_start..start_byte]
            .iter()
            .all(|&b| matches!(b, b' ' | b'\t'));
        let consumed_line_end = end_byte == bytes.len()
            || (end_byte > import.span.end() && matches!(bytes[end_byte - 1], b'\n' | b'\r'));
        if only_ws_before && consumed_line_end {
            start_byte = line_start;
        }
        let start_pos = utf16_position(sources, source_id, start_byte)?;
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
