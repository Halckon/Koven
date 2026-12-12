//! `Flip binary expression` 重构动作（SPEC-0392 §849）。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, ParsedFile},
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
