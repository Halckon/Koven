//! SPEC-0392 §896 `Convert 'if' to 'when'` 重构：
//! - 仅对包含至少一个 `else if` 分支的顶层 `if` 链提供转换，守护普通两分支 `if`。
//! - 当所有分支均为同一简单主语的 `==` 比较时，自动提取为 `when (subject) { ... }`；否则生成无主语 `when { ... }`。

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

use super::invert_if_refactor::{is_else_if_child_of_outer_if, unwrap_unbraced_else_if};

/// 为与 `requested_range` 重叠的 `if ... else if` 链生成 `Convert 'if' to 'when'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_if_to_when_refactors(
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

    let mut best: Option<(usize, ExpressionId)> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::If {
            keyword_span,
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = *node.payload()
        else {
            continue;
        };
        if keyword_span.source_id() != source_id {
            continue;
        }
        // Only apply to the root of an `if ... else if` chain (never plain 2-way `if`).
        if unwrap_unbraced_else_if(parsed, else_branch, text).is_none() {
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
        if best.is_none_or(|(best_len, _)| span_len < best_len) {
            best = Some((span_len, expr_id));
        }
    }

    let Some((_, root_if)) = best else {
        return Ok(());
    };
    let Ok(root_node) = exprs.get(root_if) else {
        return Ok(());
    };
    let Some(when_text) = render_if_chain_as_when(parsed, root_if, text) else {
        return Ok(());
    };
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(span_range(sources, root_node.span())?, when_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Convert 'if' to 'when'".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

const MAX_IF_TO_WHEN_BRANCHES: usize = 64;

fn render_if_chain_as_when(
    parsed: &ParsedFile,
    root_if: ExpressionId,
    text: &str,
) -> Option<String> {
    let exprs = parsed.ast().expressions();
    let mut branches: Vec<(ExpressionId, StatementId)> = Vec::new();
    let mut final_else: Option<StatementId> = None;
    let mut current = root_if;
    let mut completed = false;

    for _ in 0..MAX_IF_TO_WHEN_BRANCHES {
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = *exprs.get(current).ok()?.payload()
        else {
            return None;
        };
        branches.push((condition, then_branch));
        match else_branch {
            None => {
                completed = true;
                break;
            }
            Some(else_stmt) => {
                if let Some(next_if) = unwrap_unbraced_else_if(parsed, else_stmt, text) {
                    current = next_if;
                } else {
                    final_else = Some(else_stmt);
                    completed = true;
                    break;
                }
            }
        }
    }
    if !completed || branches.len() < 2 {
        return None;
    }

    let root_span = exprs.get(root_if).ok()?.span();
    let base_indent = line_indent(text, root_span.start());
    let arm_indent = format!("{base_indent}    ");
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    // Try extracting a shared equality subject (`x == v1`, `x == v2`, ...).
    let shared_subject = extract_shared_equality_subject(parsed, &branches, text);

    let mut out = String::new();
    if let Some((subject, _)) = &shared_subject {
        out.push_str(&format!("when ({subject}) {{{nl}"));
    } else {
        out.push_str(&format!("when {{{nl}"));
    }

    for (idx, &(cond_id, body_stmt)) in branches.iter().enumerate() {
        let cond_text = if let Some((_, patterns)) = &shared_subject {
            patterns[idx].clone()
        } else {
            let cond_span = exprs.get(cond_id).ok()?.span();
            text.get(cond_span.start()..cond_span.end())?
                .trim()
                .to_owned()
        };
        let body_text = render_arm_body(parsed, body_stmt, text, &arm_indent, nl)?;
        out.push_str(&format!("{arm_indent}{cond_text} -> {body_text}{nl}"));
    }

    if let Some(else_stmt) = final_else {
        let else_text = render_arm_body(parsed, else_stmt, text, &arm_indent, nl)?;
        out.push_str(&format!("{arm_indent}else -> {else_text}{nl}"));
    }

    out.push_str(&format!("{base_indent}}}"));
    Some(out)
}

fn extract_shared_equality_subject(
    parsed: &ParsedFile,
    branches: &[(ExpressionId, StatementId)],
    text: &str,
) -> Option<(String, Vec<String>)> {
    let mut candidates: Vec<Vec<(String, String)>> = Vec::with_capacity(branches.len());
    for &(cond_id, _) in branches {
        let pairs = equality_subject_pairs(parsed, cond_id, text);
        if pairs.is_empty() {
            return None;
        }
        candidates.push(pairs);
    }
    for (subject, _) in &candidates[0] {
        let mut patterns = Vec::with_capacity(branches.len());
        let mut matched_all = true;
        for branch_pairs in &candidates {
            if let Some((_, pat)) = branch_pairs.iter().find(|(s, _)| s == subject) {
                patterns.push(pat.clone());
            } else {
                matched_all = false;
                break;
            }
        }
        if matched_all {
            return Some((subject.clone(), patterns));
        }
    }
    None
}

fn equality_subject_pairs(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
    text: &str,
) -> Vec<(String, String)> {
    let exprs = parsed.ast().expressions();
    while let Ok(node) = exprs.get(expr_id) {
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    let Ok(node) = exprs.get(expr_id) else {
        return Vec::new();
    };
    let Expression::Binary {
        left,
        operator: BinaryOperator::Equal,
        right,
        ..
    } = *node.payload()
    else {
        return Vec::new();
    };
    let (Ok(l_node), Ok(r_node)) = (exprs.get(left), exprs.get(right)) else {
        return Vec::new();
    };
    let (Some(l_txt), Some(r_txt)) = (
        text.get(l_node.span().start()..l_node.span().end()),
        text.get(r_node.span().start()..r_node.span().end()),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if is_simple_subject_expr(parsed, left) {
        out.push((l_txt.trim().to_owned(), r_txt.trim().to_owned()));
    }
    if is_simple_subject_expr(parsed, right) {
        out.push((r_txt.trim().to_owned(), l_txt.trim().to_owned()));
    }
    out
}

fn is_simple_subject_expr(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    let exprs = parsed.ast().expressions();
    for _ in 0..8 {
        let Ok(node) = exprs.get(expr_id) else {
            return false;
        };
        match *node.payload() {
            Expression::Name | Expression::This => return true,
            Expression::Group { expression } => expr_id = expression,
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => expr_id = receiver,
            _ => return false,
        }
    }
    false
}

fn render_arm_body(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
    arm_indent: &str,
    nl: &str,
) -> Option<String> {
    let stmts = parsed.ast().statements();
    let stmt_node = stmts.get(stmt_id).ok()?;
    if let Statement::ControlBody { elements } = stmt_node.payload()
        && let [single] = elements.as_slice()
        && let Ok(inner_stmt) = stmts.get(*single)
        && let Statement::Expression { expression } = *inner_stmt.payload()
        && let Ok(expr_node) = parsed.ast().expressions().get(expression)
        && let Some(expr_txt) = text.get(expr_node.span().start()..expr_node.span().end())
        && !expr_txt.contains('\n')
    {
        return Some(expr_txt.trim().to_owned());
    }
    let raw = text.get(stmt_node.span().start()..stmt_node.span().end())?;
    let mut lines = raw.lines();
    let first = lines.next()?;
    let mut out = first.to_owned();
    for line in lines {
        out.push_str(nl);
        if !line.trim().is_empty() {
            out.push_str("    ");
        }
        out.push_str(line);
    }
    let _ = arm_indent;
    Some(out)
}

pub(super) fn line_indent(text: &str, offset: usize) -> &str {
    let bytes = text.as_bytes();
    let mut line_start = offset;
    while line_start > 0 && bytes[line_start - 1] != b'\n' {
        line_start -= 1;
    }
    let mut indent_end = line_start;
    while indent_end < bytes.len() && (bytes[indent_end] == b' ' || bytes[indent_end] == b'\t') {
        indent_end += 1;
    }
    &text[line_start..indent_end]
}
