//! A straight-line continuation after an authenticated conditional transfer.
//! This is a source eligibility check, not a new lowering path.
use super::*;

fn expression(checker: &Checker<'_>, stmt: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        *checker.parsed.ast().statements().get(stmt).ok()?.payload()
    else {
        return None;
    };
    Some(expression)
}

fn elements<'a>(checker: &'a Checker<'_>, arm: StatementId) -> Option<&'a [StatementId]> {
    match checker.parsed.ast().statements().get(arm).ok()?.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => Some(elements),
        _ => None,
    }
}

pub(super) fn arm_expression(checker: &Checker<'_>, arm: StatementId) -> Option<UnitExpressionId> {
    let [row] = elements(checker, arm)? else {
        return None;
    };
    expression(checker, *row).map(|id| checker.unit_expression(id))
}

pub(super) fn ordinary_expr(checker: &Checker<'_>, id: ExpressionId) -> bool {
    let unit = checker.unit_expression(id);
    if checker.typed.expression_falls_through(unit) == Some(false) {
        return false;
    }
    let Ok(row) = checker.parsed.ast().expressions().get(id) else {
        return false;
    };
    let sub = |expr| ordinary_expr(checker, expr);
    match row.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } | Expression::TypeTest { expression, .. } => {
            sub(*expression)
        }
        Expression::Prefix { operand, .. } => sub(*operand),
        Expression::String { parts } => parts.iter().all(|part| match *part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => sub(expression),
            StringPart::Error(_) => false,
        }),
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => sub(*receiver),
        Expression::Call {
            callee, arguments, ..
        } => {
            (checker.typed.call(unit).is_some_and(|call| !call.aborts())
                || checker.typed.construction(unit).is_some())
                && sub(*callee)
                && arguments.iter().all(|argument| sub(argument.value))
        }
        // Additional local control transfers are intentionally not admitted.
        _ => false,
    }
}

fn ordinary_statement(checker: &Checker<'_>, stmt: StatementId) -> bool {
    expression(checker, stmt).is_some_and(|id| ordinary_expr(checker, id))
}

pub(super) fn first_arm_expression(
    checker: &Checker<'_>,
    arm: StatementId,
) -> Option<UnitExpressionId> {
    Some(checker.unit_expression(expression(checker, *elements(checker, arm)?.first()?)?))
}

pub(super) fn ordinary_arm(checker: &Checker<'_>, arm: StatementId) -> bool {
    elements(checker, arm)
        .is_some_and(|rows| rows.iter().all(|&row| ordinary_statement(checker, row)))
}

pub(super) fn matches_transfer(
    checker: &Checker<'_>,
    arm: StatementId,
    transfer: UnitExpressionId,
    ordinary: bool,
) -> bool {
    if !ordinary {
        return arm_expression(checker, arm) == Some(transfer);
    }
    elements(checker, arm).is_some_and(|rows| {
        let Some((first, suffix)) = rows.split_first() else {
            return false;
        };
        expression(checker, *first).map(|id| checker.unit_expression(id)) == Some(transfer)
            && suffix.iter().all(|&row| ordinary_statement(checker, row))
    })
}

pub(super) fn split_site<'a>(
    checker: &Checker<'_>,
    body: &'a [StatementId],
) -> Option<(&'a [StatementId], StatementId)> {
    let ast = checker.parsed.ast();
    let mut candidates = body.iter().enumerate().filter(|(_, stmt)| {
        expression(checker, **stmt).is_some_and(|id| {
            ast.expressions()
                .get(id)
                .is_ok_and(|row| matches!(row.payload(), Expression::If { .. }))
        })
    });
    let (at, &split) = candidates.next()?;
    if candidates.next().is_some()
        || !body[at + 1..]
            .iter()
            .all(|&stmt| ordinary_statement(checker, stmt))
    {
        return None;
    }
    let mut prefix = &body[..at];
    while let [head @ .., last] = prefix {
        if !ordinary_statement(checker, *last) {
            break;
        }
        prefix = head;
    }
    Some((prefix, split))
}

pub(super) fn ordinary_tail_facts(facts: &[PlannerDropFact]) -> bool {
    facts.iter().all(|fact| {
        matches!(fact.target(), PlannerDropTarget::Temporary(_))
            && matches!(
                fact.point(),
                PlannerDropPoint::AfterStatement(_)
                    | PlannerDropPoint::AfterExpression(_)
                    | PlannerDropPoint::CallReturn(_)
            )
    })
}
