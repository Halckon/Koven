//! SPEC-0392 §892 `L0142` 循环外 `break`/`continue` QuickFix：
//! - 仅对位于 `{ ... }` 语句块中的独立 `break`/`continue` 语句提供 `Remove invalid 'break'` / `Remove invalid 'continue'`。
//! - 严禁删除嵌套在赋值/初始化器/无花括号分支中的子表达式，避免破坏语法。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::StatementId,
    parser::{Expression, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edit, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const JUMP_OUTSIDE_LOOP_CODE: &str = "L0142";

/// 为当前文档内与 `requested_range` 重叠的 `L0142` 诊断生成非法跳转语句删除修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_loop_jump_l0142_quickfixes(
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
    let mut emitted: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != JUMP_OUTSIDE_LOOP_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        let Some((keyword, stmt_span)) = find_standalone_jump_statement(parsed, diag_span, text)
        else {
            continue;
        };
        let (del_start, del_end) = statement_deletion_range(text, stmt_span);
        if !emitted.insert((del_start, del_end)) {
            continue;
        }
        let start_pos = utf16_position(sources, source_id, del_start)?;
        let end_pos = utf16_position(sources, source_id, del_end)?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(start_pos, end_pos), String::new()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: format!("Remove invalid '{keyword}'"),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_standalone_jump_statement(
    parsed: &ParsedFile,
    keyword_span: Span,
    text: &str,
) -> Option<(&'static str, Span)> {
    let (expr_id, keyword) = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| match node.payload() {
            Expression::Break { keyword_span: kw } if *kw == keyword_span => Some((id, "break")),
            Expression::Continue { keyword_span: kw } if *kw == keyword_span => {
                Some((id, "continue"))
            }
            _ => None,
        })?;

    let (stmt_id, stmt_span) =
        parsed
            .ast()
            .statements()
            .iter()
            .find_map(|(id, stmt)| match stmt.payload() {
                Statement::Expression { expression } if *expression == expr_id => {
                    Some((id, stmt.span()))
                }
                _ => None,
            })?;

    if !is_inside_braced_statement_container(parsed, stmt_id, text) {
        return None;
    }

    Some((keyword, stmt_span))
}

fn is_inside_braced_statement_container(
    parsed: &ParsedFile,
    target_stmt: StatementId,
    text: &str,
) -> bool {
    parsed.ast().statements().iter().any(|(_, stmt)| {
        let elements = match stmt.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => elements,
            _ => return false,
        };
        if !elements.contains(&target_stmt) {
            return false;
        }
        let span = stmt.span();
        text.as_bytes().get(span.start()) == Some(&b'{')
    })
}

fn statement_deletion_range(text: &str, span: Span) -> (usize, usize) {
    let bytes = text.as_bytes();
    let mut line_start = span.start();
    while line_start > 0 && bytes[line_start - 1] != b'\n' {
        line_start -= 1;
    }
    let only_indent_before = bytes[line_start..span.start()]
        .iter()
        .all(|&b| b == b' ' || b == b'\t');

    let mut after = span.end();
    if bytes.get(after) == Some(&b';') {
        after += 1;
    }
    let mut scan = after;
    while scan < bytes.len() && (bytes[scan] == b' ' || bytes[scan] == b'\t') {
        scan += 1;
    }

    if only_indent_before {
        if bytes.get(scan) == Some(&b'\r') && bytes.get(scan + 1) == Some(&b'\n') {
            return (line_start, scan + 2);
        }
        if bytes.get(scan) == Some(&b'\n') {
            return (line_start, scan + 1);
        }
        if scan == bytes.len() {
            return (line_start, scan);
        }
    }

    if bytes.get(after) == Some(&b' ') {
        after += 1;
    }
    (span.start(), after)
}
