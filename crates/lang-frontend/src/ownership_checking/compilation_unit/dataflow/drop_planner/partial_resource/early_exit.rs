//! Exact early/late exit source selection for the prepared carrier family.
use super::*;
pub(super) type OutputSite = (StatementId, ExpressionId, ExpressionId);

#[derive(Clone, Copy)]
pub(super) struct EarlySite {
    pub(super) control: UnitExpressionId,
    pub(super) condition: UnitSymbolId,
    pub(super) returned: UnitExpressionId,
    pub(super) early_output: OutputSite,
    pub(super) late_output: OutputSite,
}

pub(super) fn early_exit(
    checker: &Checker<'_>,
    outer: UnitExpressionId,
    dispatch: StatementId,
    late_output: StatementId,
    returned: UnitExpressionId,
) -> Option<EarlySite> {
    let ast = checker.parsed.ast();
    let expr = |statement| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        Some(*expression)
    };
    let control = expr(dispatch)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    let Expression::If {
        condition: original_condition,
        ..
    } = ast.expressions().get(outer.expression()).ok()?.payload()
    else {
        return None;
    };
    let place = |id| {
        checker
            .place(id)
            .ok()
            .flatten()
            .filter(|place| place.is_root())
    };
    if checker
        .typed
        .expression_type(checker.unit_expression(*condition))
        != checker.typed.types().builtin(BuiltinType::Boolean)
        || !matches!(
            ast.expressions().get(*condition).ok()?.payload(),
            Expression::Name
        )
        || !matches!((place(*condition), place(*original_condition)),
            (Some(early), Some(first)) if early.root() != first.root())
    {
        return None;
    }
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [early_output, early_return] = elements.as_slice() else {
        return None;
    };
    let early_return = checker.unit_expression(expr(*early_return)?);
    for exit in [early_return, returned] {
        if !matches!(
            ast.expressions().get(exit.expression()).ok()?.payload(),
            Expression::Return { value: None, .. }
        ) {
            return None;
        }
    }
    let output = |statement| {
        let call = expr(statement)?;
        Some((statement, call, static_output(checker, call)?))
    };
    Some(EarlySite {
        control: checker.unit_expression(control),
        condition: place(*condition)?.root(),
        returned: early_return,
        early_output: output(*early_output)?,
        late_output: output(late_output)?,
    })
}
