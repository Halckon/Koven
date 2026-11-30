//! Lexical owner qualification shared by dedicated named cleanup routes.
use super::Checker;
use crate::{ownership_checking::UnitDropPoint, source::Span, type_checking::UnitStatementId};

pub(super) fn point_in_owner(
    checker: &Checker<'_>,
    owner: Span,
    point: UnitDropPoint,
) -> Option<bool> {
    let ast = checker.parsed.ast();
    let expr = |id: crate::type_checking::UnitExpressionId| {
        (id.source_unit() == checker.source_unit)
            .then(|| {
                ast.expressions()
                    .get(id.expression())
                    .ok()
                    .map(|node| node.span())
            })
            .flatten()
    };
    let statement = |id: UnitStatementId| {
        (id.source_unit() == checker.source_unit)
            .then(|| {
                ast.statements()
                    .get(id.statement())
                    .ok()
                    .map(|node| node.span())
            })
            .flatten()
    };
    let span = match point {
        UnitDropPoint::AfterExpression(id)
        | UnitDropPoint::AfterBinaryOperands(id)
        | UnitDropPoint::CallReturn(id)
        | UnitDropPoint::ControlTransfer(id)
        | UnitDropPoint::LambdaEntry(id)
        | UnitDropPoint::BeforeReplacement(id)
        | UnitDropPoint::AfterReplacement(id)
        | UnitDropPoint::BranchEntry { control: id, .. }
        | UnitDropPoint::BranchExit { control: id, .. }
        | UnitDropPoint::WhenComparisonCompleted { control: id, .. }
        | UnitDropPoint::WhenAlternativeNoMatch { control: id, .. }
        | UnitDropPoint::WhenAlternativeMatch { control: id, .. } => expr(id),
        UnitDropPoint::AfterStatement(id) | UnitDropPoint::LoopExit(id) => statement(id),
        UnitDropPoint::FunctionEntry(id) if id.source_unit() == checker.source_unit => {
            ast.items().get(id.item()).ok().map(|node| node.span())
        }
        UnitDropPoint::FunctionEntry(_) => None,
    }?;
    Some(
        span.source_id() == owner.source_id()
            && owner.start() <= span.start()
            && span.end() <= owner.end(),
    )
}
