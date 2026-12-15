//! SPEC-0392 §897 嵌套 `if` 合并与 `&&` 拆分重构：
//! - `Merge with inner 'if'`：将无 `else` 的 `if (a) { if (b) { body } }` 合并为 `if (a && b) { body }`（为低优先级 `||` 自动补括号）。
//! - `Split '&&' into nested 'if'`：将无 `else` 的 `if (a && b) { body }` 拆分为嵌套 `if (a) { if (b) { body } }`。

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{BinaryOperator, Expression, ParsedFile, Statement},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edit, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
};

use super::{if_to_when_refactor::line_indent, invert_if_refactor::is_else_if_child_of_outer_if};

/// 为与 `requested_range` 重叠的最内层无 `else` `if` 生成合并或拆分重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_nested_if_refactors(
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
    let exprs = parsed.ast().expressions();
    let stmts = parsed.ast().statements();

    let mut best: Option<(usize, ExpressionId, ExpressionId, StatementId)> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::If {
            keyword_span,
            condition,
            then_branch,
            else_branch: None,
            ..
        } = *node.payload()
        else {
            continue;
        };
        if keyword_span.source_id() != source_id {
            continue;
        }
        if is_else_if_child_of_outer_if(parsed, expr_id, text) {
            continue;
        }
        let Ok(then_node) = stmts.get(then_branch) else {
            continue;
        };
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, then_node.span().start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let span_len = node.span().len();
        if best.is_none_or(|(best_len, ..)| span_len < best_len) {
            best = Some((span_len, expr_id, condition, then_branch));
        }
    }

    let Some((_, outer_if, outer_cond, outer_then)) = best else {
        return Ok(());
    };
    let Ok(outer_node) = exprs.get(outer_if) else {
        return Ok(());
    };
    let outer_range = span_range(sources, outer_node.span())?;
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    // 1. Merge with inner `if`: `if (a) { if (b) { body } }` -> `if (a && b) { body }`.
    if let Some((inner_cond, inner_then)) = extract_sole_inner_if_without_else(parsed, outer_then)
        && let Some(outer_cond_txt) = format_and_operand(parsed, outer_cond, text)
        && let Some(inner_cond_txt) = format_and_operand(parsed, inner_cond, text)
        && let Ok(inner_then_node) = stmts.get(inner_then)
        && let Some(inner_body_raw) =
            text.get(inner_then_node.span().start()..inner_then_node.span().end())
    {
        let body_txt = dedent_subsequent_lines(inner_body_raw, nl);
        let replacement = format!("if ({outer_cond_txt} && {inner_cond_txt}) {body_txt}");
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(outer_range, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Merge with inner 'if'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    // 2. Split `&&` into nested `if`: `if (a && b) { body }` -> `if (a) { if (b) { body } }`.
    if let Some((left_id, right_id)) = unwrap_top_level_and(parsed, outer_cond)
        && let (Ok(left_node), Ok(right_node), Ok(then_node)) = (
            exprs.get(left_id),
            exprs.get(right_id),
            stmts.get(outer_then),
        )
        && let (Some(left_txt), Some(right_txt), Some(then_raw)) = (
            text.get(left_node.span().start()..left_node.span().end()),
            text.get(right_node.span().start()..right_node.span().end()),
            text.get(then_node.span().start()..then_node.span().end()),
        )
    {
        let base_indent = line_indent(text, outer_node.span().start());
        let inner_indent = format!("{base_indent}    ");
        let body_txt = indent_subsequent_lines(then_raw, nl);
        let replacement = format!(
            "if ({}) {{{nl}{inner_indent}if ({}) {body_txt}{nl}{base_indent}}}",
            left_txt.trim(),
            right_txt.trim(),
        );
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(outer_range, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Split '&&' into nested 'if'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn extract_sole_inner_if_without_else(
    parsed: &ParsedFile,
    outer_then: StatementId,
) -> Option<(ExpressionId, StatementId)> {
    let stmts = parsed.ast().statements();
    let stmt_node = stmts.get(outer_then).ok()?;
    let inner_expr = match stmt_node.payload() {
        Statement::Expression { expression } => *expression,
        Statement::ControlBody { elements } => {
            let [single] = elements.as_slice() else {
                return None;
            };
            let inner_stmt = stmts.get(*single).ok()?;
            let Statement::Expression { expression } = inner_stmt.payload() else {
                return None;
            };
            *expression
        }
        _ => return None,
    };
    let expr_node = parsed.ast().expressions().get(inner_expr).ok()?;
    match *expr_node.payload() {
        Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } => Some((condition, then_branch)),
        _ => None,
    }
}

fn unwrap_top_level_and(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
) -> Option<(ExpressionId, ExpressionId)> {
    let exprs = parsed.ast().expressions();
    while let Ok(node) = exprs.get(expr_id) {
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    let node = exprs.get(expr_id).ok()?;
    match *node.payload() {
        Expression::Binary {
            left,
            operator: BinaryOperator::LogicalAnd,
            right,
            ..
        } => Some((left, right)),
        _ => None,
    }
}

fn format_and_operand(parsed: &ParsedFile, expr_id: ExpressionId, text: &str) -> Option<String> {
    let exprs = parsed.ast().expressions();
    let node = exprs.get(expr_id).ok()?;
    let raw = text.get(node.span().start()..node.span().end())?.trim();
    let needs_parens = matches!(
        node.payload(),
        Expression::Binary {
            operator: BinaryOperator::LogicalOr | BinaryOperator::Elvis,
            ..
        } | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Assignment { .. }
    );
    if needs_parens {
        Some(format!("({raw})"))
    } else {
        Some(raw.to_owned())
    }
}

fn indent_subsequent_lines(raw: &str, nl: &str) -> String {
    let mut lines = raw.lines();
    let Some(first) = lines.next() else {
        return raw.to_owned();
    };
    let mut out = first.to_owned();
    for line in lines {
        out.push_str(nl);
        if !line.trim().is_empty() {
            out.push_str("    ");
        }
        out.push_str(line);
    }
    out
}

fn dedent_subsequent_lines(raw: &str, nl: &str) -> String {
    let mut lines = raw.lines();
    let Some(first) = lines.next() else {
        return raw.to_owned();
    };
    let mut out = first.to_owned();
    for line in lines {
        out.push_str(nl);
        let stripped = line
            .strip_prefix("    ")
            .or_else(|| line.strip_prefix('\t'))
            .unwrap_or(line);
        out.push_str(stripped);
    }
    out
}
