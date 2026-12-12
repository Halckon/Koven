//! `when` 表达式分支诊断 QuickFix：`L0108`（重复 `else`）、`L0109`（非末尾 `else`）（§836）与 `L0110`（重复覆盖条件/分支）（§859）。

use std::collections::BTreeSet;

use lang_frontend::{
    parser::{Expression, ParsedFile, WhenCondition, WhenEntry},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, build_single_file_edits, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const DUPLICATE_WHEN_ELSE_CODE: &str = "L0108";
const NON_FINAL_WHEN_ELSE_CODE: &str = "L0109";
const DUPLICATE_WHEN_COVERAGE_CODE: &str = "L0110";

#[allow(clippy::too_many_arguments)]
pub(super) fn add_when_else_quickfixes(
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
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut handled_dup: BTreeSet<usize> = BTreeSet::new();
    let mut handled_move: BTreeSet<usize> = BTreeSet::new();
    let mut handled_dup_cov: BTreeSet<usize> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let code = diag.code().to_string();
        match code.as_str() {
            DUPLICATE_WHEN_ELSE_CODE if handled_dup.insert(diag.primary_span().start()) => {
                let Some((entries, idx)) = find_when_else_entry(parsed, diag.primary_span()) else {
                    continue;
                };
                let entry = &entries[idx];
                let Some(del_range) =
                    when_entry_delete_range(sources, source_id, text, entry.span, idx > 0)?
                else {
                    continue;
                };
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(del_range, String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove duplicate 'else' branch".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            NON_FINAL_WHEN_ELSE_CODE if handled_move.insert(diag.primary_span().start()) => {
                let Some((entries, idx)) = find_when_else_entry(parsed, diag.primary_span()) else {
                    continue;
                };
                // Only offer moving `else` to the end when it is the sole `else` branch.
                let else_count = entries.iter().filter(|e| e.else_span.is_some()).count();
                if else_count != 1 || idx + 1 >= entries.len() {
                    continue;
                }
                let entry = &entries[idx];
                let last_entry = &entries[entries.len() - 1];
                let Some(edits) = build_move_else_to_end_edits(
                    sources,
                    source_id,
                    text,
                    nl,
                    entry.span,
                    last_entry.span,
                )?
                else {
                    continue;
                };
                let edit =
                    build_single_file_edits(uri, doc_version, edits, supports_document_changes);
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Move 'else' branch to end of 'when'".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            DUPLICATE_WHEN_COVERAGE_CODE if handled_dup_cov.insert(diag.primary_span().start()) => {
                let Some((entries, entry_idx, cond_idx)) =
                    find_when_condition_entry(parsed, diag.primary_span())
                else {
                    continue;
                };
                let entry = &entries[entry_idx];
                if entry.conditions.len() <= 1 {
                    let Some(del_range) = when_entry_delete_range(
                        sources,
                        source_id,
                        text,
                        entry.span,
                        entry_idx > 0,
                    )?
                    else {
                        continue;
                    };
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove redundant 'when' branch".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                } else {
                    let Some(cond_span) =
                        when_condition_byte_range(parsed, &entry.conditions[cond_idx])
                    else {
                        continue;
                    };
                    let del_span = if cond_idx > 0 {
                        let Some(prev_span) =
                            when_condition_byte_range(parsed, &entry.conditions[cond_idx - 1])
                        else {
                            continue;
                        };
                        (prev_span.1, cond_span.1)
                    } else {
                        let Some(next_span) =
                            when_condition_byte_range(parsed, &entry.conditions[cond_idx + 1])
                        else {
                            continue;
                        };
                        (cond_span.0, next_span.0)
                    };
                    if del_span.0 >= del_span.1 || del_span.1 > text.len() {
                        continue;
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, del_span.0)?,
                        utf16_position(sources, source_id, del_span.1)?,
                    );
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove duplicate 'when' condition".to_owned(),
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

fn find_when_condition_entry(
    parsed: &ParsedFile,
    target_span: Span,
) -> Option<(&[WhenEntry], usize, usize)> {
    let target = (target_span.start(), target_span.end());
    for (_, expr_node) in parsed.ast().expressions().iter() {
        if let Expression::When { entries, .. } = expr_node.payload() {
            for (entry_idx, entry) in entries.iter().enumerate() {
                for (cond_idx, cond) in entry.conditions.iter().enumerate() {
                    if when_condition_byte_range(parsed, cond) == Some(target) {
                        return Some((entries.as_slice(), entry_idx, cond_idx));
                    }
                }
            }
        }
    }
    None
}

fn when_condition_byte_range(parsed: &ParsedFile, cond: &WhenCondition) -> Option<(usize, usize)> {
    match cond {
        WhenCondition::Expression(expr_id) => {
            let span = parsed.ast().expressions().get(*expr_id).ok()?.span();
            Some((span.start(), span.end()))
        }
        WhenCondition::TypeTest {
            operator_span,
            type_ref,
            ..
        } => {
            let end = parsed.ast().type_refs().get(*type_ref).ok()?.span().end();
            Some((operator_span.start(), end))
        }
        WhenCondition::Contains {
            operator_span,
            expression,
            ..
        } => {
            let end = parsed
                .ast()
                .expressions()
                .get(*expression)
                .ok()?
                .span()
                .end();
            Some((operator_span.start(), end))
        }
    }
}

fn find_when_else_entry(parsed: &ParsedFile, else_span: Span) -> Option<(&[WhenEntry], usize)> {
    for (_, expr_node) in parsed.ast().expressions().iter() {
        if let Expression::When { entries, .. } = expr_node.payload()
            && let Some(idx) = entries
                .iter()
                .position(|entry| entry.else_span == Some(else_span))
        {
            return Some((entries.as_slice(), idx));
        }
    }
    None
}

fn line_start_of(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

fn line_indent_of(text: &str, offset: usize) -> &str {
    let start = line_start_of(text, offset);
    let rest = &text[start..offset];
    let ws_len = rest
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    &rest[..ws_len]
}

fn is_standalone_entry_lines(text: &str, span: Span) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let line_start = line_start_of(text, span.start());
    let only_ws_before = bytes[line_start..span.start()]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'));
    if !only_ws_before {
        return None;
    }
    let mut end = span.end();
    while end < bytes.len() && matches!(bytes[end], b' ' | b'\t') {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b';' {
        end += 1;
        while end < bytes.len() && matches!(bytes[end], b' ' | b'\t') {
            end += 1;
        }
    }
    if end < bytes.len() && bytes[end] == b'\r' {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'\n' {
        end += 1;
        return Some((line_start, end));
    }
    if end == bytes.len() {
        return Some((line_start, end));
    }
    None
}

fn when_entry_delete_range(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    entry_span: Span,
    has_prev: bool,
) -> Result<Option<Range>, PositionMappingError> {
    if entry_span.end() > text.len() {
        return Ok(None);
    }
    if let Some((start, end)) = is_standalone_entry_lines(text, entry_span) {
        return Ok(Some(Range::new(
            utf16_position(sources, source_id, start)?,
            utf16_position(sources, source_id, end)?,
        )));
    }
    let bytes = text.as_bytes();
    let mut start = entry_span.start();
    let mut end = entry_span.end();
    // Try consuming trailing `;` + spaces first (for inline non-last entries).
    let mut after = end;
    while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
        after += 1;
    }
    if after < bytes.len() && bytes[after] == b';' {
        after += 1;
        while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
            after += 1;
        }
        end = after;
    } else if has_prev {
        // Otherwise consume preceding `;` + spaces (for inline final duplicate entry).
        let mut before = start;
        while before > 0 && matches!(bytes[before - 1], b' ' | b'\t') {
            before -= 1;
        }
        if before > 0 && bytes[before - 1] == b';' {
            before -= 1;
            while before > 0 && matches!(bytes[before - 1], b' ' | b'\t') {
                before -= 1;
            }
            start = before;
        }
    }
    Ok(Some(Range::new(
        utf16_position(sources, source_id, start)?,
        utf16_position(sources, source_id, end)?,
    )))
}

fn build_move_else_to_end_edits(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    nl: &str,
    entry_span: Span,
    last_span: Span,
) -> Result<Option<Vec<TextEdit>>, PositionMappingError> {
    if entry_span.end() > text.len()
        || last_span.end() > text.len()
        || entry_span.end() > last_span.start()
    {
        return Ok(None);
    }
    let entry_text = &text[entry_span.start()..entry_span.end()];
    let bytes = text.as_bytes();

    if let Some((del_start, del_end)) = is_standalone_entry_lines(text, entry_span)
        && del_end <= last_span.start()
    {
        // Multi-line `when`: delete standalone line(s) and append after the last entry's line end.
        let indent = line_indent_of(text, last_span.start());
        let mut insert_at = last_span.end();
        while insert_at < bytes.len() && matches!(bytes[insert_at], b' ' | b'\t') {
            insert_at += 1;
        }
        if insert_at < bytes.len() && bytes[insert_at] == b';' {
            insert_at += 1;
        } else {
            insert_at = last_span.end();
        }
        let del_range = Range::new(
            utf16_position(sources, source_id, del_start)?,
            utf16_position(sources, source_id, del_end)?,
        );
        let ins_pos = utf16_position(sources, source_id, insert_at)?;
        return Ok(Some(vec![
            TextEdit::new(del_range, String::new()),
            TextEdit::new(
                Range::new(ins_pos, ins_pos),
                format!("{nl}{indent}{entry_text}"),
            ),
        ]));
    }

    // Inline `;`-separated `when` (e.g. `when (x) { else -> 0; 1 -> 10 }`).
    let mut del_end = entry_span.end();
    while del_end < bytes.len() && matches!(bytes[del_end], b' ' | b'\t') {
        del_end += 1;
    }
    if del_end < bytes.len() && bytes[del_end] == b';' {
        del_end += 1;
        while del_end < bytes.len() && matches!(bytes[del_end], b' ' | b'\t') {
            del_end += 1;
        }
    }
    if del_end > last_span.start() {
        return Ok(None);
    }
    let del_range = Range::new(
        utf16_position(sources, source_id, entry_span.start())?,
        utf16_position(sources, source_id, del_end)?,
    );
    let ins_pos = utf16_position(sources, source_id, last_span.end())?;
    Ok(Some(vec![
        TextEdit::new(del_range, String::new()),
        TextEdit::new(Range::new(ins_pos, ins_pos), format!("; {entry_text}")),
    ]))
}
