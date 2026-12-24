//! SPEC-0392 §904：`Apply De Morgan's law` 重构（`!(a && b)` <-> `!a || !b`、`!(a || b)` <-> `!a && !b`，含父级优先级括号保护）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, ParsedFile, PrefixOperator},
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range};

use super::{
    super::{build_single_file_edit, ranges_overlap},
    invert_if_refactor::negate_condition_text,
};

/// 针对 `!(a && b)` / `!(a || b)` 与 `!a && !b` / `!a || !b` 提供 `Apply De Morgan's law` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_de_morgan_refactors(
    typed: &CompilationUnitTypes,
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    // Direction 1: Distribute `!` across `&&` / `||` (`!(a && b)` -> `!a || !b`).
    for (prefix_id, node) in parsed.ast().expressions().iter() {
        let Expression::Prefix {
            operator: PrefixOperator::Not,
            operator_span: not_span,
            operand,
        } = *node.payload()
        else {
            continue;
        };
        if not_span.source_id() != source_id {
            continue;
        }
        let inner_id = unwrap_groups(parsed, operand);
        let Ok(inner_node) = parsed.ast().expressions().get(inner_id) else {
            continue;
        };
        let Expression::Binary {
            left,
            operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
            operator_span: bin_op_span,
            right,
        } = *inner_node.payload()
        else {
            continue;
        };
        let overlaps_not = ranges_overlap(span_range(sources, not_span)?, requested_range);
        let overlaps_bin = ranges_overlap(span_range(sources, bin_op_span)?, requested_range);
        if !overlaps_not && !overlaps_bin {
            continue;
        }
        let prefix_span = node.span();
        if !handled.insert((prefix_span.start(), prefix_span.end())) {
            continue;
        }

        let new_op = flip_logical_op(op);
        let Some(lhs) = negate_operand_for_logical(typed, parsed, source_unit, text, left, new_op)
        else {
            continue;
        };
        let Some(rhs) = negate_operand_for_logical(typed, parsed, source_unit, text, right, new_op)
        else {
            continue;
        };
        let core = format!("{lhs} {} {rhs}", logical_op_str(new_op));
        let replacement = if parent_needs_parens_for_logical(parsed, prefix_id, new_op) {
            format!("({core})")
        } else {
            core
        };
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, prefix_span)?, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Apply De Morgan's law".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    // Direction 2: Factor `!` out of `!a && !b` / `!a || !b` -> `!(a || b)` / `!(a && b)`.
    for (bin_id, node) in parsed.ast().expressions().iter() {
        let Expression::Binary {
            left,
            operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
            operator_span,
            right,
        } = *node.payload()
        else {
            continue;
        };
        if operator_span.source_id() != source_id {
            continue;
        }
        if !ranges_overlap(span_range(sources, operator_span)?, requested_range) {
            continue;
        }
        if is_direct_negated_child(parsed, bin_id) {
            continue;
        }
        let bin_span = node.span();
        let (Some(lhs_inner), Some(rhs_inner)) = (
            strip_logical_not(parsed, left),
            strip_logical_not(parsed, right),
        ) else {
            // 两侧没有可同时提取的 `!`：整体双重取反（SPEC-0392 §855）。
            let new_op = flip_logical_op(op);
            let negate = |operand| {
                negate_operand_for_logical(typed, parsed, source_unit, text, operand, new_op)
            };
            if let (Some(lhs), Some(rhs)) = (negate(left), negate(right)) {
                let (old, new) = (logical_op_str(op), logical_op_str(new_op));
                let replacement = format!("!({lhs} {new} {rhs})");
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Replace '{old}' with '{new}'"),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(span_range(sources, bin_span)?, replacement),
                        supports_document_changes,
                    )),
                    ..CodeAction::default()
                }));
            }
            continue;
        };
        if !handled.insert((bin_span.start(), bin_span.end())) {
            continue;
        }

        let new_op = flip_logical_op(op);
        let Some(lhs_text) = format_operand_for_logical(parsed, text, lhs_inner, new_op) else {
            continue;
        };
        let Some(rhs_text) = format_operand_for_logical(parsed, text, rhs_inner, new_op) else {
            continue;
        };
        let replacement = format!("!({lhs_text} {} {rhs_text})", logical_op_str(new_op));
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, bin_span)?, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Apply De Morgan's law".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn unwrap_groups(parsed: &ParsedFile, mut expr_id: ExpressionId) -> ExpressionId {
    while let Ok(node) = parsed.ast().expressions().get(expr_id) {
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    expr_id
}

fn strip_logical_not(parsed: &ParsedFile, expr_id: ExpressionId) -> Option<ExpressionId> {
    let unwrapped = unwrap_groups(parsed, expr_id);
    let node = parsed.ast().expressions().get(unwrapped).ok()?;
    match *node.payload() {
        Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } => Some(operand),
        _ => None,
    }
}

fn flip_logical_op(op: BinaryOperator) -> BinaryOperator {
    match op {
        BinaryOperator::LogicalAnd => BinaryOperator::LogicalOr,
        BinaryOperator::LogicalOr => BinaryOperator::LogicalAnd,
        other => other,
    }
}

fn logical_op_str(op: BinaryOperator) -> &'static str {
    match op {
        BinaryOperator::LogicalAnd => "&&",
        BinaryOperator::LogicalOr => "||",
        _ => "&&",
    }
}

fn negate_operand_for_logical(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    text: &str,
    expr_id: ExpressionId,
    target_op: BinaryOperator,
) -> Option<String> {
    if let Some(inner) = strip_logical_not(parsed, expr_id) {
        return format_operand_for_logical(parsed, text, inner, target_op);
    }
    negate_condition_text(typed, parsed, source_unit, expr_id, text)
}

fn format_operand_for_logical(
    parsed: &ParsedFile,
    text: &str,
    expr_id: ExpressionId,
    target_op: BinaryOperator,
) -> Option<String> {
    let unwrapped = unwrap_groups(parsed, expr_id);
    let node = parsed.ast().expressions().get(unwrapped).ok()?;
    if matches!(node.payload(), Expression::Error) {
        return None;
    }
    let raw = text.get(node.span().start()..node.span().end())?.trim();
    if raw.is_empty() {
        return None;
    }
    let needs_parens = matches!(
        (target_op, node.payload()),
        (
            BinaryOperator::LogicalAnd,
            Expression::Binary {
                operator: BinaryOperator::LogicalOr,
                ..
            }
        ) | (_, Expression::Assignment { .. })
    );
    if needs_parens {
        Some(format!("({raw})"))
    } else {
        Some(raw.to_owned())
    }
}

fn is_direct_negated_child(parsed: &ParsedFile, target_id: ExpressionId) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        matches!(
            *node.payload(),
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            } if unwrap_groups(parsed, operand) == target_id
        )
    })
}

fn parent_needs_parens_for_logical(
    parsed: &ParsedFile,
    child_id: ExpressionId,
    new_op: BinaryOperator,
) -> bool {
    for (_, node) in parsed.ast().expressions().iter() {
        match *node.payload() {
            Expression::Group { expression } if expression == child_id => return false,
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } if left == child_id || right == child_id => {
                return !matches!(
                    (new_op, operator),
                    (BinaryOperator::LogicalOr, BinaryOperator::LogicalOr)
                        | (BinaryOperator::LogicalAnd, BinaryOperator::LogicalAnd)
                        | (BinaryOperator::LogicalAnd, BinaryOperator::LogicalOr)
                );
            }
            Expression::Prefix { operand, .. } if operand == child_id => return true,
            Expression::Member { receiver, .. }
            | Expression::Index { receiver, .. }
            | Expression::CallableReference {
                receiver: Some(receiver),
                ..
            } if receiver == child_id => return true,
            Expression::Call { callee, .. } if callee == child_id => return true,
            Expression::NonNullAssert { operand, .. } if operand == child_id => return true,
            Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. }
                if expression == child_id =>
            {
                return true;
            }
            Expression::Propagate { value, .. } if value == child_id => return true,
            _ => {}
        }
    }
    false
}
