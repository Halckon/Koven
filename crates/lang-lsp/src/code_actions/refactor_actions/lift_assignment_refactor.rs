//! SPEC-0392 §906：`Lift assignment out of 'if'` 重构（统一 `if`-`else if`-`else` 各分支末行对同一纯目标的简单赋值 `=`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{AssignmentOperator, Expression, ParsedFile, Statement},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

use super::{
    super::{build_single_file_edits, ranges_overlap},
    invert_if_refactor::{is_else_if_child_of_outer_if, unwrap_unbraced_else_if},
};

/// 针对所有分支末尾均对同一纯目标执行简单赋值 `=` 的完整 `if`-`else` 语句，提供 `Lift assignment out of 'if'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_lift_assignment_refactors(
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (_, stmt_node) in parsed.ast().statements().iter() {
        let Statement::Expression { expression } = *stmt_node.payload() else {
            continue;
        };
        let Ok(expr_node) = parsed.ast().expressions().get(expression) else {
            continue;
        };
        let expr_span = expr_node.span();
        if expr_span.source_id() != source_id {
            continue;
        }
        let Expression::If { keyword_span, .. } = *expr_node.payload() else {
            continue;
        };
        if is_else_if_child_of_outer_if(parsed, expression, text) {
            continue;
        }
        if !ranges_overlap(span_range(sources, keyword_span)?, requested_range) {
            continue;
        }
        if !handled.insert((expr_span.start(), expr_span.end())) {
            continue;
        }

        let mut target_text: Option<String> = None;
        let mut removals: Vec<(usize, usize)> = Vec::new();
        if !collect_if_assignment_removals(
            parsed,
            expression,
            text,
            &mut target_text,
            &mut removals,
        ) || removals.is_empty()
        {
            continue;
        }
        let Some(target_text) = target_text else {
            continue;
        };

        let mut edits = Vec::with_capacity(removals.len() + 1);
        let insert_pos = utf16_position(sources, source_id, expr_span.start())?;
        edits.push(TextEdit::new(
            Range::new(insert_pos, insert_pos),
            format!("{target_text} = "),
        ));
        for (start, end) in removals {
            edits.push(TextEdit::new(
                Range::new(
                    utf16_position(sources, source_id, start)?,
                    utf16_position(sources, source_id, end)?,
                ),
                String::new(),
            ));
        }
        let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Lift assignment out of 'if'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn collect_if_assignment_removals(
    parsed: &ParsedFile,
    if_expr_id: ExpressionId,
    text: &str,
    expected_target: &mut Option<String>,
    removals: &mut Vec<(usize, usize)>,
) -> bool {
    let Ok(node) = parsed.ast().expressions().get(if_expr_id) else {
        return false;
    };
    let Expression::If {
        then_branch,
        else_branch: Some(else_stmt),
        ..
    } = *node.payload()
    else {
        return false;
    };
    if !record_branch_assignment(parsed, then_branch, text, expected_target, removals) {
        return false;
    }

    if let Some(nested_if) = unwrap_unbraced_else_if(parsed, else_stmt, text) {
        return collect_if_assignment_removals(parsed, nested_if, text, expected_target, removals);
    }
    record_branch_assignment(parsed, else_stmt, text, expected_target, removals)
}

fn record_branch_assignment(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
    expected_target: &mut Option<String>,
    removals: &mut Vec<(usize, usize)>,
) -> bool {
    let Some((target, removal)) = extract_branch_trailing_assignment(parsed, stmt_id, text) else {
        return false;
    };
    match expected_target {
        Some(existing) if existing != &target => return false,
        None => *expected_target = Some(target),
        Some(_) => {}
    }
    removals.push(removal);
    true
}

fn extract_branch_trailing_assignment(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
) -> Option<(String, (usize, usize))> {
    let stmt_node = parsed.ast().statements().get(stmt_id).ok()?;
    let leaf_expr = match stmt_node.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            let last_id = *elements.last()?;
            let last_node = parsed.ast().statements().get(last_id).ok()?;
            match *last_node.payload() {
                Statement::Expression { expression } => expression,
                _ => return None,
            }
        }
        Statement::Expression { expression } => *expression,
        _ => return None,
    };
    let expr_node = parsed.ast().expressions().get(leaf_expr).ok()?;
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = *expr_node.payload()
    else {
        return None;
    };
    if !is_pure_assignment_target(parsed, target) {
        return None;
    }
    let val_node = parsed.ast().expressions().get(value).ok()?;
    if matches!(val_node.payload(), Expression::Error) {
        return None;
    }
    let target_node = parsed.ast().expressions().get(target).ok()?;
    let target_raw = text
        .get(target_node.span().start()..target_node.span().end())?
        .trim();
    if target_raw.is_empty() || target_raw.contains('\n') {
        return None;
    }
    let assign_start = expr_node.span().start();
    let val_start = val_node.span().start();
    (assign_start < val_start).then_some((target_raw.to_owned(), (assign_start, val_start)))
}

fn is_pure_assignment_target(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match *node.payload() {
        Expression::Name | Expression::This => true,
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => is_pure_assignment_target(parsed, receiver),
        _ => false,
    }
}
