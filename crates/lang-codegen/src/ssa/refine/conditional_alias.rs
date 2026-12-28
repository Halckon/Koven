//! Recover only the binary selector and control bodies certified by the alias cleanup.
use super::*;
mod retained;
mod retained_map;
use lang_frontend::{
    ownership_checking::UnitConditionalAliasCleanup, parser::WhenCondition,
    type_checking::UnitStatementId,
};
pub(super) use retained::{RetainedCallShape, retained_shape};
pub(super) use retained_map::retained_map_shape;

pub(super) fn conditional_alias_split(
    receipt: &UnitConditionalAliasCleanup,
    expression: &Expression,
) -> Option<(ExpressionId, [StatementId; 2])> {
    match (receipt.when_condition(), expression) {
        (
            None,
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            },
        ) => Some((*condition, [*then_branch, *other])),
        (
            Some(selector),
            Expression::When {
                subject: None,
                entries,
                ..
            },
        ) => {
            let [matched, missed] = entries.as_slice() else {
                return None;
            };
            let [WhenCondition::Expression(expression)] = matched.conditions.as_slice() else {
                return None;
            };
            if receipt.view_end().is_some()
                || matched.else_span.is_some()
                || missed.else_span.is_none()
                || !missed.conditions.is_empty()
                || selector != UnitExpressionId::new(receipt.points().0.source_unit(), *expression)
            {
                return None;
            }
            Some((*expression, [matched.body, missed.body]))
        }
        _ => None,
    }
}

pub(super) fn alias_if(expression: &Expression) -> Option<(ExpressionId, [StatementId; 2])> {
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = expression
    else {
        return None;
    };
    Some((*condition, [*then_branch, *other]))
}

/// The exact retained alias prefix can share ordinary provider emission only
/// when neither its backedge nor its exhaustion claims a flat Drop ordinal.
pub(super) fn alias_loop_prefix(
    inputs: &RefineInputs<'_>,
    statement: UnitStatementId,
) -> Option<(ExpressionId, StatementId, StatementId)> {
    use lang_frontend::{
        ownership_checking::{
            UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind,
            UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::Statement,
        type_checking::{
            IterationProvider, SequentialContainerKind, UnitSequentialIterationBinding,
        },
    };
    let ast = inputs.parsed.ast();
    if statement.source_unit() != inputs.source_unit {
        return None;
    }
    let Statement::For { source, body, .. } =
        ast.statements().get(statement.statement()).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let plan = inputs.ordinary_iteration(statement)?;
    let descriptor = plan.descriptor();
    if descriptor.source() != UnitExpressionId::new(inputs.source_unit, *source)
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || descriptor.binding() != &UnitSequentialIterationBinding::Discard
        || inputs.typed.types().get(descriptor.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root())
        || !plan.bindings().is_empty()
    {
        return None;
    }
    let [a, b] = plan.exits() else {
        return None;
    };
    let body_point = UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *body));
    let exit_point = UnitDropPoint::LoopExit(statement);
    let matches_body = |exit: &lang_frontend::ownership_checking::UnitIterationExitPlan| {
        exit.point() == body_point
            && exit.kind() == UnitIterationExitKind::Fallthrough
            && exit.actions() == [Action::EndElement(statement)]
    };
    let matches_exit = |exit: &lang_frontend::ownership_checking::UnitIterationExitPlan| {
        exit.point() == exit_point
            && exit.kind() == UnitIterationExitKind::Exhaustion
            && exit.actions()
                == [
                    Action::FinishProvider(statement),
                    Action::EndSource(statement),
                ]
    };
    ((matches_body(a) && matches_exit(b)) || (matches_body(b) && matches_exit(a)))
        .then_some((*source, *body, *only))
}

/// Same ordinary provider contract, but the owned environment is not called or
/// touched in the body. Check the actual scalar marker before normal emission.
pub(super) fn owned_idle_provider(
    inputs: &RefineInputs<'_>,
    statement: UnitStatementId,
) -> Option<(ExpressionId, StatementId)> {
    use lang_frontend::parser::{Item, LiteralKind, Statement, VariableKind};
    let (source, body, marker) = alias_loop_prefix(inputs, statement)?;
    let ast = inputs.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(marker).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    matches!(
        ast.expressions().get(*initializer).ok()?.payload(),
        Expression::Literal(LiteralKind::Integer(_))
    )
    .then_some((source, body))
}
