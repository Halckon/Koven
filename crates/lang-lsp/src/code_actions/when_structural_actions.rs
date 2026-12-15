//! SPEC-0392 §884：`when` 结构诊断 QuickFix（`L0108` 重复 `else`、`L0109` 错位 `else`、`L0110` 重复覆盖分支/条件）。

use std::collections::BTreeSet;

use lang_frontend::{
    parser::{Expression, ParsedFile, WhenCondition, WhenEntry},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, build_single_file_edits, ranges_overlap};

const DUPLICATE_WHEN_ELSE_CODE: &str = "L0108";
const NON_FINAL_WHEN_ELSE_CODE: &str = "L0109";
const DUPLICATE_WHEN_COVERAGE_CODE: &str = "L0110";

/// 针对 `L0108`、`L0109`、`L0110` 生成确定性的 `when` 结构修复动作。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_when_structural_quickfixes(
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
    let mut handled_l0108: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut handled_l0109: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut handled_l0110: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        let code = diag.code().to_string();
        if code != DUPLICATE_WHEN_ELSE_CODE
            && code != NON_FINAL_WHEN_ELSE_CODE
            && code != DUPLICATE_WHEN_COVERAGE_CODE
        {
            continue;
        }
        let primary = diag.primary_span();
        if primary.source_id() != source_id {
            continue;
        }
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let key = (primary.start(), primary.end());

        match code.as_str() {
            DUPLICATE_WHEN_ELSE_CODE => {
                if !handled_l0108.insert(key) {
                    continue;
                }
                if let Some((entries, entry_idx)) = find_when_else_entry(parsed, primary) {
                    let (del_start, del_end) = delete_when_entry_range(text, entries, entry_idx);
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(
                            Range::new(
                                utf16_position(sources, source_id, del_start)?,
                                utf16_position(sources, source_id, del_end)?,
                            ),
                            String::new(),
                        ),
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
            }
            NON_FINAL_WHEN_ELSE_CODE => {
                if !handled_l0109.insert(key) {
                    continue;
                }
                if let Some((entries, entry_idx)) = find_when_else_entry(parsed, primary) {
                    // Only move a unique non-final `else` entry so moving cannot leave duplicate `else`.
                    let else_count = entries.iter().filter(|e| e.else_span.is_some()).count();
                    if else_count != 1 || entry_idx + 1 >= entries.len() {
                        continue;
                    }
                    if let Some(edits) =
                        build_move_else_to_end_edits(sources, source_id, text, entries, entry_idx)?
                    {
                        let edit = build_single_file_edits(
                            uri,
                            doc_version,
                            edits,
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Move 'else' branch to end".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                }
            }
            DUPLICATE_WHEN_COVERAGE_CODE => {
                if !handled_l0110.insert(key) {
                    continue;
                }
                if let Some((entries, entry_idx, cond_idx)) =
                    find_when_condition_entry(parsed, primary)
                {
                    let entry = &entries[entry_idx];
                    if entry.conditions.len() <= 1 {
                        let (del_start, del_end) =
                            delete_when_entry_range(text, entries, entry_idx);
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(
                                Range::new(
                                    utf16_position(sources, source_id, del_start)?,
                                    utf16_position(sources, source_id, del_end)?,
                                ),
                                String::new(),
                            ),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Remove duplicate 'when' branch".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    } else if let Some((del_start, del_end)) =
                        delete_when_condition_range(parsed, &entry.conditions, cond_idx)
                    {
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(
                                Range::new(
                                    utf16_position(sources, source_id, del_start)?,
                                    utf16_position(sources, source_id, del_end)?,
                                ),
                                String::new(),
                            ),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Remove duplicate condition".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                }
            }
            _ => {}
        }
    }

    Ok(())
}

fn find_when_else_entry(
    parsed: &ParsedFile,
    else_span: lang_frontend::source::Span,
) -> Option<(&[WhenEntry], usize)> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::When { entries, .. } = node.payload() else {
            continue;
        };
        if let Some(idx) = entries.iter().position(|e| e.else_span == Some(else_span)) {
            return Some((entries.as_slice(), idx));
        }
    }
    None
}

fn find_when_condition_entry(
    parsed: &ParsedFile,
    diag_span: lang_frontend::source::Span,
) -> Option<(&[WhenEntry], usize, usize)> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::When { entries, .. } = node.payload() else {
            continue;
        };
        for (entry_idx, entry) in entries.iter().enumerate() {
            for (cond_idx, condition) in entry.conditions.iter().enumerate() {
                let cond_diag_span = condition_diag_span(parsed, condition)?;
                if cond_diag_span == diag_span {
                    return Some((entries.as_slice(), entry_idx, cond_idx));
                }
            }
        }
    }
    None
}

fn condition_diag_span(
    parsed: &ParsedFile,
    condition: &WhenCondition,
) -> Option<lang_frontend::source::Span> {
    match condition {
        WhenCondition::Expression(expr_id) => parsed
            .ast()
            .expressions()
            .get(*expr_id)
            .ok()
            .map(|n| n.span()),
        WhenCondition::TypeTest { operator_span, .. }
        | WhenCondition::Contains { operator_span, .. } => Some(*operator_span),
    }
}

fn condition_full_byte_span(
    parsed: &ParsedFile,
    condition: &WhenCondition,
) -> Option<(usize, usize)> {
    match condition {
        WhenCondition::Expression(expr_id) => parsed
            .ast()
            .expressions()
            .get(*expr_id)
            .ok()
            .map(|n| (n.span().start(), n.span().end())),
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

fn delete_when_condition_range(
    parsed: &ParsedFile,
    conditions: &[WhenCondition],
    cond_idx: usize,
) -> Option<(usize, usize)> {
    let cur = condition_full_byte_span(parsed, conditions.get(cond_idx)?)?;
    if cond_idx > 0 {
        let prev = condition_full_byte_span(parsed, conditions.get(cond_idx - 1)?)?;
        if prev.1 <= cur.1 {
            return Some((prev.1, cur.1));
        }
    } else if let Some(next_cond) = conditions.get(1) {
        let next = condition_full_byte_span(parsed, next_cond)?;
        if cur.0 <= next.0 {
            return Some((cur.0, next.0));
        }
    }
    None
}

fn entry_is_standalone_lines(text: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let before = text.get(line_start..start)?;
    if !before.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let after = text.get(end..line_end)?.trim();
    if after.is_empty() || after == ";" {
        let next_line_start = if line_end < text.len() {
            line_end + 1
        } else {
            line_end
        };
        return Some((line_start, next_line_start));
    }
    None
}

fn delete_when_entry_range(text: &str, entries: &[WhenEntry], entry_idx: usize) -> (usize, usize) {
    let entry = &entries[entry_idx];
    let start = entry.span.start();
    let end = entry.span.end();

    if let Some(full_line_range) = entry_is_standalone_lines(text, start, end) {
        return full_line_range;
    }

    // Inline / semicolon-separated entry: consume trailing `;` + horizontal spaces if present.
    let trailing_limit = entries
        .get(entry_idx + 1)
        .map_or(text.len(), |next| next.span.start());
    if let Some(after) = text.get(end..trailing_limit)
        && let Some(semi_rel) = after.find(';')
        && after[..semi_rel].chars().all(|c| c == ' ' || c == '\t')
    {
        let mut del_end = end + semi_rel + 1;
        while let Some(b) = text.as_bytes().get(del_end) {
            if *b == b' ' || *b == b'\t' {
                del_end += 1;
            } else {
                break;
            }
        }
        return (start, del_end);
    }

    // Otherwise consume leading `;` + horizontal spaces between previous entry and this entry.
    if entry_idx > 0 {
        let prev_end = entries[entry_idx - 1].span.end();
        if let Some(between) = text.get(prev_end..start)
            && let Some(semi_rel) = between.rfind(';')
            && between[semi_rel + 1..]
                .chars()
                .all(|c| c == ' ' || c == '\t')
        {
            let mut del_start = prev_end + semi_rel;
            while del_start > prev_end
                && matches!(text.as_bytes().get(del_start - 1), Some(b' ' | b'\t'))
            {
                del_start -= 1;
            }
            return (del_start, end);
        }
    }

    (start, end)
}

fn build_move_else_to_end_edits(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    entries: &[WhenEntry],
    entry_idx: usize,
) -> Result<Option<Vec<TextEdit>>, PositionMappingError> {
    let entry = &entries[entry_idx];
    let last = entries.last().expect("entries is non-empty");
    let Some(entry_text) = text.get(entry.span.start()..entry.span.end()) else {
        return Ok(None);
    };
    let (del_start, del_end) = delete_when_entry_range(text, entries, entry_idx);
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let standalone = entry_is_standalone_lines(text, entry.span.start(), entry.span.end())
        .is_some()
        && entry_is_standalone_lines(text, last.span.start(), last.span.end()).is_some();

    let (insert_offset, insert_text) = if standalone {
        let last_line_start = text[..last.span.start()].rfind('\n').map_or(0, |i| i + 1);
        let indent = text
            .get(last_line_start..last.span.start())
            .unwrap_or("        ");
        let last_line_end = text[last.span.end()..]
            .find('\n')
            .map_or(text.len(), |i| last.span.end() + i);
        let trailing_on_last = text.get(last.span.end()..last_line_end).unwrap_or("");
        let insert_at = if trailing_on_last.trim() == ";" {
            last_line_end
        } else {
            last.span.end()
        };
        (insert_at, format!("{nl}{indent}{entry_text}"))
    } else {
        // Inline `;`-separated when: insert after last entry (respecting optional trailing `;`).
        let mut insert_at = last.span.end();
        let mut prefix = "; ";
        if let Some(after_last) = text.get(last.span.end()..) {
            let trimmed_ws = after_last.len() - after_last.trim_start_matches([' ', '\t']).len();
            if after_last[trimmed_ws..].starts_with(';') {
                insert_at = last.span.end() + trimmed_ws + 1;
                prefix = " ";
            }
        }
        (insert_at, format!("{prefix}{entry_text}"))
    };

    if del_end > insert_offset {
        return Ok(None);
    }

    let del_edit = TextEdit::new(
        Range::new(
            utf16_position(sources, source_id, del_start)?,
            utf16_position(sources, source_id, del_end)?,
        ),
        String::new(),
    );
    let ins_pos = utf16_position(sources, source_id, insert_offset)?;
    let ins_edit = TextEdit::new(Range::new(ins_pos, ins_pos), insert_text);

    Ok(Some(vec![del_edit, ins_edit]))
}
