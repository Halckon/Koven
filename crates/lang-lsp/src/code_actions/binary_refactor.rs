//! 二元表达式重构：`Flip binary expression`（§849）与 De Morgan 布尔重构（§855）。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, ParsedFile, PrefixOperator},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edits, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 当光标位于关系运算符或可交换二元运算符上时，提供左右操作数互换重构（排除减法与字符串 `+` 拼接）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_flip_binary_refactor_actions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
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
    let mut best: Option<(
        usize,
        lang_frontend::source::Span,
        lang_frontend::source::Span,
        lang_frontend::source::Span,
        lang_frontend::source::Span,
        &'static str,
    )> = None;

    for (expr_id, node) in parsed.ast().expressions().iter() {
        let Expression::Binary {
            left,
            operator,
            operator_span,
            right,
        } = *node.payload()
        else {
            continue;
        };
        let expr_span = node.span();
        if expr_span.source_id() != source_id
            || operator_span.source_id() != source_id
            || expr_span.end() > text.len()
        {
            continue;
        }
        let op_range = span_range(sources, operator_span)?;
        if !ranges_overlap(op_range, requested_range) {
            continue;
        }
        let Some(flipped_op) =
            flipped_operator(snapshot, source_unit, expr_id, left, right, operator)
        else {
            continue;
        };
        let Ok(left_node) = parsed.ast().expressions().get(left) else {
            continue;
        };
        let Ok(right_node) = parsed.ast().expressions().get(right) else {
            continue;
        };
        if matches!(left_node.payload(), Expression::Error)
            || matches!(right_node.payload(), Expression::Error)
        {
            continue;
        }
        let left_span = left_node.span();
        let right_span = right_node.span();
        if !(expr_span.start() <= left_span.start()
            && left_span.end() <= operator_span.start()
            && operator_span.end() <= right_span.start()
            && right_span.end() <= expr_span.end())
        {
            continue;
        }
        let len = expr_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((
                len,
                expr_span,
                left_span,
                operator_span,
                right_span,
                flipped_op,
            ));
        }
    }

    let Some((_, expr_span, left_span, operator_span, right_span, flipped_op)) = best else {
        return Ok(());
    };
    let prefix = &text[expr_span.start()..left_span.start()];
    let left_text = &text[left_span.start()..left_span.end()];
    let before_op = &text[left_span.end()..operator_span.start()];
    let after_op = &text[operator_span.end()..right_span.start()];
    let right_text = &text[right_span.start()..right_span.end()];
    let suffix = &text[right_span.end()..expr_span.end()];
    let new_text =
        format!("{prefix}{right_text}{before_op}{flipped_op}{after_op}{left_text}{suffix}");

    let edit = TextEdit {
        range: span_range(sources, expr_span)?,
        new_text,
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Flip binary expression".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(build_single_file_edits(
            uri,
            doc_version,
            vec![edit],
            supports_document_changes,
        )),
        ..CodeAction::default()
    }));
    Ok(())
}

fn flipped_operator(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    operator: BinaryOperator,
) -> Option<&'static str> {
    match operator {
        BinaryOperator::Equal => Some("=="),
        BinaryOperator::NotEqual => Some("!="),
        BinaryOperator::Less => Some(">"),
        BinaryOperator::LessEqual => Some(">="),
        BinaryOperator::Greater => Some("<"),
        BinaryOperator::GreaterEqual => Some("<="),
        BinaryOperator::Multiply => Some("*"),
        BinaryOperator::LogicalAnd => Some("&&"),
        BinaryOperator::LogicalOr => Some("||"),
        BinaryOperator::Add => {
            let typed = snapshot.typed()?;
            let is_string = |id: ExpressionId| {
                typed
                    .expression_type(UnitExpressionId::new(source_unit, id))
                    .and_then(|ty| typed.types().get(ty))
                    .is_some_and(|k| matches!(k, UnitTypeKind::Builtin(BuiltinType::String)))
            };
            if is_string(expr_id) || is_string(left) || is_string(right) {
                None
            } else {
                Some("+")
            }
        }
        _ => None,
    }
}

/// 当光标位于 `&&` 或 `||` 运算符上时，提供 De Morgan 定律布尔重构（SPEC-0392 §855）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_de_morgan_refactor_actions(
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
    let mut best: Option<(
        usize,
        ExpressionId,
        lang_frontend::source::Span,
        ExpressionId,
        BinaryOperator,
        ExpressionId,
    )> = None;

    for (expr_id, node) in parsed.ast().expressions().iter() {
        let Expression::Binary {
            left,
            operator,
            operator_span,
            right,
        } = *node.payload()
        else {
            continue;
        };
        if !matches!(
            operator,
            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
        ) {
            continue;
        }
        let expr_span = node.span();
        if expr_span.source_id() != source_id
            || operator_span.source_id() != source_id
            || expr_span.end() > text.len()
        {
            continue;
        }
        let op_range = span_range(sources, operator_span)?;
        if !ranges_overlap(op_range, requested_range) {
            continue;
        }
        let Ok(left_node) = parsed.ast().expressions().get(left) else {
            continue;
        };
        let Ok(right_node) = parsed.ast().expressions().get(right) else {
            continue;
        };
        if matches!(left_node.payload(), Expression::Error)
            || matches!(right_node.payload(), Expression::Error)
        {
            continue;
        }
        let len = expr_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((len, expr_id, expr_span, left, operator, right));
        }
    }

    let Some((_, expr_id, expr_span, left, operator, right)) = best else {
        return Ok(());
    };

    let outer_not_span = find_enclosing_not_span(parsed, expr_id, source_id);
    let (title, new_op) = match operator {
        BinaryOperator::LogicalAnd => ("Replace '&&' with '||'", "||"),
        BinaryOperator::LogicalOr => ("Replace '||' with '&&'", "&&"),
        _ => return Ok(()),
    };

    let neg_left = format_negated_operand(parsed, text, left, new_op);
    let neg_right = format_negated_operand(parsed, text, right, new_op);
    let (replace_span, new_text) = if let Some(not_span) = outer_not_span {
        (not_span, format!("{neg_left} {new_op} {neg_right}"))
    } else {
        (expr_span, format!("!({neg_left} {new_op} {neg_right})"))
    };

    let edit = TextEdit {
        range: span_range(sources, replace_span)?,
        new_text,
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(build_single_file_edits(
            uri,
            doc_version,
            vec![edit],
            supports_document_changes,
        )),
        ..CodeAction::default()
    }));
    Ok(())
}

fn find_enclosing_not_span(
    parsed: &ParsedFile,
    target_id: ExpressionId,
    source_id: SourceId,
) -> Option<lang_frontend::source::Span> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } = *node.payload()
        else {
            continue;
        };
        if node.span().source_id() != source_id {
            continue;
        }
        let mut cur = operand;
        while let Ok(cur_node) = parsed.ast().expressions().get(cur) {
            if cur == target_id {
                return Some(node.span());
            }
            if let Expression::Group { expression } = *cur_node.payload() {
                cur = expression;
            } else {
                break;
            }
        }
    }
    None
}

fn format_negated_operand(
    parsed: &ParsedFile,
    text: &str,
    operand_id: ExpressionId,
    new_op: &str,
) -> String {
    let negated = super::if_refactor::invert_condition(parsed, text, operand_id);
    if new_op == "&&" && unwraps_to_logical_or(parsed, operand_id) {
        format!("({negated})")
    } else {
        negated
    }
}

fn unwraps_to_logical_or(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    while let Ok(node) = parsed.ast().expressions().get(expr_id) {
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            } => {
                let mut inner = operand;
                while let Ok(inner_node) = parsed.ast().expressions().get(inner) {
                    match *inner_node.payload() {
                        Expression::Group { expression } => inner = expression,
                        Expression::Binary {
                            operator: BinaryOperator::LogicalOr,
                            ..
                        } => return true,
                        _ => return false,
                    }
                }
                return false;
            }
            _ => return false,
        }
    }
    false
}
