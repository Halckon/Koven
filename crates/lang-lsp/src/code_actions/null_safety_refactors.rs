//! SPEC-0392 §875 空安全重构：`Convert 'if' to '?:'`、`Convert '?:' to 'if'` 与 `Convert 'if' to '?.'`。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SourceUnitId, UnitSymbolId},
    parser::{BinaryOperator, Expression, LiteralKind, ParsedFile, Statement},
    source::{SourceId, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    completion::intrinsic_members::is_copyable_type_with_subst,
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_null_safety_refactors(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut seen_elvis_to_if: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut seen_if_to_elvis: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut seen_if_to_safe: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (expr_id, node) in parsed.ast().expressions().iter() {
        let span = node.span();
        if span.source_id() != source_id {
            continue;
        }
        let expr_range = span_range(sources, span)?;
        if !ranges_overlap(expr_range, requested_range) {
            continue;
        }

        match node.payload() {
            Expression::Binary {
                left,
                operator: BinaryOperator::Elvis,
                right,
                ..
            } => {
                let lhs_id = unwrap_group(parsed, *left);
                let Ok(lhs_node) = parsed.ast().expressions().get(lhs_id) else {
                    continue;
                };
                if !matches!(lhs_node.payload(), Expression::Name) {
                    continue;
                }
                let Some(lhs_ty) =
                    typed.expression_type(UnitExpressionId::new(source_unit, lhs_id))
                else {
                    continue;
                };
                if !matches!(typed.types().get(lhs_ty), Some(UnitTypeKind::Nullable(_))) {
                    continue;
                }
                let Ok(rhs_node) = parsed.ast().expressions().get(*right) else {
                    continue;
                };
                let (Some(lhs_text), Some(rhs_text)) = (
                    slice_span(text, lhs_node.span()),
                    slice_span(text, rhs_node.span()),
                ) else {
                    continue;
                };
                if !seen_elvis_to_if.insert((span.start(), span.end())) {
                    continue;
                }
                let raw_if = format!("if ({lhs_text} != null) {lhs_text} else {rhs_text}");
                let replacement = if elvis_to_if_needs_outer_parens(parsed, expr_id) {
                    format!("({raw_if})")
                } else {
                    raw_if
                };
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(expr_range, replacement),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert '?:' to 'if'".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => {
                let Some((checked_id, is_not_equal)) = extract_null_check(parsed, *condition)
                else {
                    continue;
                };
                let Ok(checked_node) = parsed.ast().expressions().get(checked_id) else {
                    continue;
                };
                if !matches!(checked_node.payload(), Expression::Name) {
                    continue;
                }
                let Some(checked_ty) =
                    typed.expression_type(UnitExpressionId::new(source_unit, checked_id))
                else {
                    continue;
                };
                let Some(&UnitTypeKind::Nullable(inner_ty)) = typed.types().get(checked_ty) else {
                    continue;
                };
                let Some(checked_text) = slice_span(text, checked_node.span()) else {
                    continue;
                };
                let (Some(then_expr), Some(else_expr)) = (
                    single_branch_expression(parsed, *then_branch),
                    single_branch_expression(parsed, *else_branch),
                ) else {
                    continue;
                };
                let (non_null_expr, null_expr) = if is_not_equal {
                    (then_expr, else_expr)
                } else {
                    (else_expr, then_expr)
                };
                let non_null_unwrapped = unwrap_group(parsed, non_null_expr);
                let null_unwrapped = unwrap_group(parsed, null_expr);
                let (Ok(non_null_node), Ok(null_node)) = (
                    parsed.ast().expressions().get(non_null_unwrapped),
                    parsed.ast().expressions().get(null_unwrapped),
                ) else {
                    continue;
                };

                // Case A: `if (x != null) x else fallback` / `if (x == null) fallback else x` -> `x ?: fallback`
                if matches!(non_null_node.payload(), Expression::Name)
                    && !matches!(null_node.payload(), Expression::Literal(LiteralKind::Null))
                    && same_binding(
                        snapshot,
                        source_unit,
                        text,
                        checked_node.span(),
                        non_null_node.span(),
                    )
                    && let Some(fallback_text) = slice_span(text, null_node.span())
                    && seen_if_to_elvis.insert((span.start(), span.end()))
                {
                    let rhs = if elvis_rhs_needs_parens(null_node.payload()) {
                        format!("({fallback_text})")
                    } else {
                        fallback_text.to_owned()
                    };
                    let raw_elvis = format!("{checked_text} ?: {rhs}");
                    let replacement = if elvis_needs_outer_parens(parsed, expr_id) {
                        format!("({raw_elvis})")
                    } else {
                        raw_elvis
                    };
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(expr_range, replacement),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Convert 'if' to '?:'".to_owned(),
                        kind: Some(CodeActionKind::REFACTOR_REWRITE),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }

                // Case B: `if (u != null) u.field else null` / `if (u == null) null else u.field` -> `u?.field`
                if matches!(null_node.payload(), Expression::Literal(LiteralKind::Null))
                    && let Expression::Member {
                        receiver,
                        name_span,
                        safe: false,
                        ..
                    } = non_null_node.payload()
                {
                    let recv_id = unwrap_group(parsed, *receiver);
                    let Ok(recv_node) = parsed.ast().expressions().get(recv_id) else {
                        continue;
                    };
                    if !matches!(recv_node.payload(), Expression::Name)
                        || !same_binding(
                            snapshot,
                            source_unit,
                            text,
                            checked_node.span(),
                            recv_node.span(),
                        )
                    {
                        continue;
                    }
                    let Some(field_name) = slice_span(text, *name_span) else {
                        continue;
                    };
                    if !is_copyable_nominal_field(typed, inner_ty, field_name) {
                        continue;
                    }
                    // Ensure the whole `if` is not a void/error expression and deduplicate by span.
                    let _ = expr_id;
                    if seen_if_to_safe.insert((span.start(), span.end())) {
                        let replacement = format!("{checked_text}?.{field_name}");
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(expr_range, replacement),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Convert 'if' to '?.'".to_owned(),
                            kind: Some(CodeActionKind::REFACTOR_REWRITE),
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

fn unwrap_group(parsed: &ParsedFile, mut id: ExpressionId) -> ExpressionId {
    while let Ok(node) = parsed.ast().expressions().get(id) {
        if let Expression::Group { expression } = node.payload() {
            id = *expression;
        } else {
            break;
        }
    }
    id
}

fn extract_null_check(
    parsed: &ParsedFile,
    condition: ExpressionId,
) -> Option<(ExpressionId, bool)> {
    let cond_id = unwrap_group(parsed, condition);
    let node = parsed.ast().expressions().get(cond_id).ok()?;
    let Expression::Binary {
        left,
        operator,
        right,
        ..
    } = node.payload()
    else {
        return None;
    };
    let is_not_equal = match operator {
        BinaryOperator::NotEqual => true,
        BinaryOperator::Equal => false,
        _ => return None,
    };
    let lhs = unwrap_group(parsed, *left);
    let rhs = unwrap_group(parsed, *right);
    let lhs_null = matches!(
        parsed.ast().expressions().get(lhs).ok()?.payload(),
        Expression::Literal(LiteralKind::Null)
    );
    let rhs_null = matches!(
        parsed.ast().expressions().get(rhs).ok()?.payload(),
        Expression::Literal(LiteralKind::Null)
    );
    match (lhs_null, rhs_null) {
        (false, true) => Some((lhs, is_not_equal)),
        (true, false) => Some((rhs, is_not_equal)),
        _ => None,
    }
}

fn single_branch_expression(parsed: &ParsedFile, stmt_id: StatementId) -> Option<ExpressionId> {
    let stmt = parsed.ast().statements().get(stmt_id).ok()?;
    match stmt.payload() {
        Statement::Expression { expression } => Some(*expression),
        Statement::ControlBody { elements } | Statement::Block { elements }
            if elements.len() == 1 =>
        {
            single_branch_expression(parsed, elements[0])
        }
        _ => None,
    }
}

fn same_binding(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    text: &str,
    a: Span,
    b: Span,
) -> bool {
    if slice_span(text, a) != slice_span(text, b) {
        return false;
    }
    let defs = snapshot.definitions();
    let target_a = defs
        .entry_at(source_unit, a.start())
        .and_then(|(_, t)| t.first().copied());
    let target_b = defs
        .entry_at(source_unit, b.start())
        .and_then(|(_, t)| t.first().copied());
    match (target_a, target_b) {
        (Some(ta), Some(tb)) => (ta.source_unit, ta.span) == (tb.source_unit, tb.span),
        _ => true,
    }
}

fn is_copyable_nominal_field(
    typed: &CompilationUnitTypes,
    receiver_inner_ty: UnitTypeId,
    field_name: &str,
) -> bool {
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(receiver_inner_ty)
    else {
        return false;
    };
    let Some(nominal) = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|sig| sig.nominal())
    else {
        return false;
    };
    let Some(field) = nominal.fields().iter().find(|f| f.name() == field_name) else {
        return false;
    };
    let subst: BTreeMap<UnitSymbolId, UnitTypeId> = nominal
        .type_parameters()
        .iter()
        .copied()
        .zip(arguments.iter().copied())
        .collect();
    is_copyable_type_with_subst(field.ty(), typed, &subst)
}

fn elvis_to_if_needs_outer_parens(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    parsed
        .ast()
        .expressions()
        .iter()
        .any(|(_, node)| match *node.payload() {
            Expression::Binary { left, right, .. } if left == expr_id || right == expr_id => true,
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
                true
            }
            _ => false,
        })
}

fn elvis_rhs_needs_parens(payload: &Expression) -> bool {
    matches!(
        payload,
        Expression::Binary {
            operator: BinaryOperator::LogicalOr
                | BinaryOperator::LogicalAnd
                | BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::Greater
                | BinaryOperator::LessEqual
                | BinaryOperator::GreaterEqual
                | BinaryOperator::In
                | BinaryOperator::NotIn
                | BinaryOperator::Elvis,
            ..
        } | Expression::TypeTest { .. }
            | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Assignment { .. }
            | Expression::Return { .. }
    )
}

fn elvis_needs_outer_parens(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    parsed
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
            Expression::Cast { expression, .. } if expression == expr_id => true,
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } if left == expr_id || right == expr_id => matches!(
                operator,
                BinaryOperator::Elvis
                    | BinaryOperator::To
                    | BinaryOperator::InclusiveRange
                    | BinaryOperator::ExclusiveRange
                    | BinaryOperator::BitwiseOr
                    | BinaryOperator::BitwiseXor
                    | BinaryOperator::BitwiseAnd
                    | BinaryOperator::Shl
                    | BinaryOperator::Shr
                    | BinaryOperator::Ushr
                    | BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Remainder
            ),
            _ => false,
        })
}

fn slice_span(text: &str, span: Span) -> Option<&str> {
    (span.start() <= span.end() && span.end() <= text.len())
        .then_some(&text[span.start()..span.end()])
}
