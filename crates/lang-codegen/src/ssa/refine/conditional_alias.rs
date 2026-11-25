//! Recover only the binary selector and control bodies certified by the alias cleanup.
use super::*;
use lang_frontend::{ownership_checking::UnitConditionalAliasCleanup, parser::WhenCondition};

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
