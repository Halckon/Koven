//! SPEC-0392 §910：`Simplify boolean expression` 重构（严格基于 `typed` 校验非空 `Boolean` 类型，守护可空 `Boolean?`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, LiteralKind, ParsedFile, PrefixOperator, Statement},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range};

use super::{
    super::{build_single_file_edit, ranges_overlap},
    invert_if_refactor::{is_else_if_child_of_outer_if, negate_condition_text},
};

/// 针对 `x == true` / `x == false` / `x != true` / `x != false`、`!!x` 与 `if (c) true else false` 提供布尔化简重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_simplify_boolean_refactors(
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

    for (expr_id, node) in parsed.ast().expressions().iter() {
        let expr_span = node.span();
        if expr_span.source_id() != source_id {
            continue;
        }

        let candidate: Option<String> = match *node.payload() {
            Expression::Binary {
                left,
                operator: op @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                operator_span,
                right,
            } => {
                if !ranges_overlap(span_range(sources, operator_span)?, requested_range) {
                    continue;
                }
                let (other, lit_val) = match (
                    extract_bool_literal(parsed, left),
                    extract_bool_literal(parsed, right),
                ) {
                    (Some(b), None) => (right, b),
                    (None, Some(b)) => (left, b),
                    _ => continue,
                };
                if !is_non_null_boolean(typed, source_unit, other) {
                    continue;
                }
                let keep_same = matches!(
                    (op, lit_val),
                    (BinaryOperator::Equal, true) | (BinaryOperator::NotEqual, false)
                );
                let core = if keep_same {
                    extract_trimmed_expr(parsed, other, text)
                } else {
                    negate_condition_text(typed, parsed, source_unit, other, text)
                };
                core.map(|c| maybe_wrap_for_parent(parsed, expr_id, other, !keep_same, &c))
            }
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operator_span: outer_not,
                operand,
            } => {
                let inner_id = unwrap_groups(parsed, operand);
                let Ok(inner_node) = parsed.ast().expressions().get(inner_id) else {
                    continue;
                };
                let Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operator_span: inner_not,
                    operand: target,
                } = *inner_node.payload()
                else {
                    continue;
                };
                let overlaps = ranges_overlap(span_range(sources, outer_not)?, requested_range)
                    || ranges_overlap(span_range(sources, inner_not)?, requested_range);
                if !overlaps || !is_non_null_boolean(typed, source_unit, target) {
                    continue;
                }
                extract_trimmed_expr(parsed, target, text)
                    .map(|c| maybe_wrap_for_parent(parsed, expr_id, target, false, &c))
            }
            Expression::If {
                keyword_span,
                condition,
                then_branch,
                else_branch: Some(else_stmt),
                ..
            } => {
                if is_else_if_child_of_outer_if(parsed, expr_id, text) {
                    continue;
                }
                if !ranges_overlap(span_range(sources, keyword_span)?, requested_range) {
                    continue;
                }
                let (Some(then_b), Some(else_b)) = (
                    extract_branch_bool_literal(parsed, then_branch),
                    extract_branch_bool_literal(parsed, else_stmt),
                ) else {
                    continue;
                };
                if then_b == else_b || !is_non_null_boolean(typed, source_unit, condition) {
                    continue;
                }
                let core = if then_b {
                    extract_trimmed_expr(parsed, condition, text)
                } else {
                    negate_condition_text(typed, parsed, source_unit, condition, text)
                };
                core.map(|c| maybe_wrap_for_parent(parsed, expr_id, condition, !then_b, &c))
            }
            _ => None,
        };

        let Some(replacement) = candidate else {
            continue;
        };
        if !handled.insert((expr_span.start(), expr_span.end())) {
            continue;
        }
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, expr_span)?, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Simplify boolean expression".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn is_non_null_boolean(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return false;
    };
    matches!(
        typed.types().get(ty_id),
        Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
    )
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

fn extract_bool_literal(parsed: &ParsedFile, expr_id: ExpressionId) -> Option<bool> {
    let unwrapped = unwrap_groups(parsed, expr_id);
    let node = parsed.ast().expressions().get(unwrapped).ok()?;
    match *node.payload() {
        Expression::Literal(LiteralKind::Boolean(b)) => Some(b),
        _ => None,
    }
}

fn extract_branch_bool_literal(parsed: &ParsedFile, stmt_id: StatementId) -> Option<bool> {
    let stmt = parsed.ast().statements().get(stmt_id).ok()?;
    let expr_id = match stmt.payload() {
        Statement::Expression { expression } => *expression,
        Statement::Block { elements } | Statement::ControlBody { elements }
            if elements.len() == 1 =>
        {
            let inner_stmt = parsed.ast().statements().get(elements[0]).ok()?;
            match *inner_stmt.payload() {
                Statement::Expression { expression } => expression,
                _ => return None,
            }
        }
        _ => return None,
    };
    extract_bool_literal(parsed, expr_id)
}

fn extract_trimmed_expr(parsed: &ParsedFile, expr_id: ExpressionId, text: &str) -> Option<String> {
    let unwrapped = unwrap_groups(parsed, expr_id);
    let node = parsed.ast().expressions().get(unwrapped).ok()?;
    if matches!(node.payload(), Expression::Error) {
        return None;
    }
    let slice = text.get(node.span().start()..node.span().end())?.trim();
    (!slice.is_empty()).then(|| slice.to_owned())
}

#[derive(Clone, Copy)]
enum ReplacementShape {
    Atom,
    Prefix,
    BinaryPrec(u8),
    Low,
}

fn replacement_shape(
    parsed: &ParsedFile,
    source_expr_id: ExpressionId,
    negated: bool,
    replacement: &str,
) -> ReplacementShape {
    if negated && replacement.starts_with('!') {
        return ReplacementShape::Prefix;
    }
    let mut effective_id = unwrap_groups(parsed, source_expr_id);
    if negated
        && let Ok(node) = parsed.ast().expressions().get(effective_id)
        && let Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } = *node.payload()
    {
        effective_id = unwrap_groups(parsed, operand);
    }
    let Ok(node) = parsed.ast().expressions().get(effective_id) else {
        return ReplacementShape::Low;
    };
    match *node.payload() {
        Expression::Name
        | Expression::This
        | Expression::Literal(_)
        | Expression::String { .. }
        | Expression::Member { .. }
        | Expression::Call { .. }
        | Expression::Index { .. }
        | Expression::NonNullAssert { .. }
        | Expression::Propagate { .. } => ReplacementShape::Atom,
        Expression::Prefix { .. } => ReplacementShape::Prefix,
        Expression::Binary { operator, .. } => {
            ReplacementShape::BinaryPrec(binary_precedence(operator))
        }
        Expression::TypeTest { .. } => ReplacementShape::BinaryPrec(6),
        _ => ReplacementShape::Low,
    }
}

fn maybe_wrap_for_parent(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    source_expr_id: ExpressionId,
    negated: bool,
    replacement: &str,
) -> String {
    let shape = replacement_shape(parsed, source_expr_id, negated, replacement);
    if matches!(shape, ReplacementShape::Atom) {
        return replacement.to_owned();
    }
    let needs_parens = parsed
        .ast()
        .expressions()
        .iter()
        .any(|(_, node)| match *node.payload() {
            Expression::Prefix { operand, .. } if operand == expr_id => true,
            Expression::Member { receiver, .. }
            | Expression::Index { receiver, .. }
            | Expression::CallableReference {
                receiver: Some(receiver),
                ..
            } if receiver == expr_id => true,
            Expression::Call { callee, .. } if callee == expr_id => true,
            Expression::NonNullAssert { operand, .. } if operand == expr_id => true,
            Expression::Propagate { value, .. } if value == expr_id => true,
            Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. }
                if expression == expr_id =>
            {
                !matches!(shape, ReplacementShape::Prefix)
            }
            Expression::Binary {
                left,
                operator: parent_op,
                right,
                ..
            } if left == expr_id || right == expr_id => match shape {
                ReplacementShape::Atom | ReplacementShape::Prefix => false,
                ReplacementShape::Low => true,
                ReplacementShape::BinaryPrec(inner_prec) => {
                    let parent_prec = binary_precedence(parent_op);
                    inner_prec < parent_prec || (inner_prec == parent_prec && right == expr_id)
                }
            },
            _ => false,
        });
    if needs_parens {
        format!("({replacement})")
    } else {
        replacement.to_owned()
    }
}

const fn binary_precedence(op: BinaryOperator) -> u8 {
    match op {
        BinaryOperator::LogicalOr => 2,
        BinaryOperator::LogicalAnd => 3,
        BinaryOperator::Equal | BinaryOperator::NotEqual => 4,
        BinaryOperator::Less
        | BinaryOperator::Greater
        | BinaryOperator::LessEqual
        | BinaryOperator::GreaterEqual => 5,
        BinaryOperator::In | BinaryOperator::NotIn => 6,
        BinaryOperator::Elvis => 7,
        BinaryOperator::To => 8,
        BinaryOperator::InclusiveRange | BinaryOperator::ExclusiveRange => 9,
        BinaryOperator::BitwiseOr => 10,
        BinaryOperator::BitwiseXor => 11,
        BinaryOperator::BitwiseAnd => 12,
        BinaryOperator::Shl | BinaryOperator::Shr | BinaryOperator::Ushr => 13,
        BinaryOperator::Add | BinaryOperator::Subtract => 14,
        BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Remainder => 15,
    }
}
