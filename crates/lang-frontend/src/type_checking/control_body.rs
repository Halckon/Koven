//! Shared control-body source ranges and tail expression selection.
use crate::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, LiteralKind, ParsedFile, Statement},
    source::{SourceMap, Span},
};

use super::{
    TypeCheckingError,
    nullable_when_kernel::{
        ControlBodyStmtKind, ControlBodyTailStep, NullExprShape, NullExprStep,
        control_body_tail_step, function_end_span_start, null_expr_step,
    },
};

pub(super) fn function_end_span(
    sources: &SourceMap,
    parsed: &ParsedFile,
    body: StatementId,
) -> Result<Span, TypeCheckingError> {
    let span = parsed.ast().statements().get(body)?.span();
    if let Some(recovery) = parsed.block_closer_recovery(body) {
        return Ok(recovery);
    }
    let start = function_end_span_start(span.end(), sources.slice(span)?.ends_with('}'));
    Ok(sources.span(span.source_id(), start, span.end())?)
}

pub(super) fn ends_in_null(
    parsed: &ParsedFile,
    statement: StatementId,
) -> Result<bool, TypeCheckingError> {
    match tail_expression(parsed, statement)? {
        Some(expression) => null_expression(parsed, expression),
        None => Ok(false),
    }
}

pub(super) fn tail_expression(
    parsed: &ParsedFile,
    mut statement: StatementId,
) -> Result<Option<ExpressionId>, TypeCheckingError> {
    loop {
        let payload = parsed.ast().statements().get(statement)?.payload();
        let (kind, has_last) = match payload {
            Statement::ControlBody { elements } => {
                (ControlBodyStmtKind::ControlBody, !elements.is_empty())
            }
            Statement::Expression { .. } => (ControlBodyStmtKind::Expression, false),
            _ => (ControlBodyStmtKind::Other, false),
        };
        match control_body_tail_step(kind, has_last) {
            ControlBodyTailStep::DescendLast => {
                if let Statement::ControlBody { elements } = payload
                    && let Some(&last) = elements.last()
                {
                    statement = last;
                }
            }
            ControlBodyTailStep::YieldExpression => {
                if let Statement::Expression { expression } = payload {
                    return Ok(Some(*expression));
                }
            }
            ControlBodyTailStep::Stop => return Ok(None),
        }
    }
}

fn null_expression(
    parsed: &ParsedFile,
    mut expression: ExpressionId,
) -> Result<bool, TypeCheckingError> {
    loop {
        let payload = parsed.ast().expressions().get(expression)?.payload();
        let shape = match payload {
            Expression::Group { .. } => NullExprShape::Group,
            Expression::Literal(LiteralKind::Null) => NullExprShape::NullLiteral,
            _ => NullExprShape::Other,
        };
        match null_expr_step(shape) {
            NullExprStep::UnwrapGroup => {
                if let Expression::Group { expression: inner } = payload {
                    expression = *inner;
                }
            }
            NullExprStep::IsNull => return Ok(true),
            NullExprStep::NotNull => return Ok(false),
        }
    }
}
