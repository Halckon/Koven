use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GuardedTransfer {
    pub(super) control: UnitExpressionId,
    pub(super) condition: UnitExpressionId,
    pub(super) arm: UnitStatementId,
    pub(super) jump: UnitExpressionId,
    pub(super) role: TransferExit,
}

/// Pin the authored guard and its taken arm, never synthesize a comparison
/// or guess the trip on which the jump occurs.
pub(super) fn expected(
    checker: &Checker<'_>,
    tail: &[ExpressionId],
    root: UnitSymbolId,
) -> Option<GuardedTransfer> {
    expected_with_common_borrow(checker, tail, root, None)
}

pub(super) fn expected_with_common_borrow(
    checker: &Checker<'_>,
    tail: &[ExpressionId],
    root: UnitSymbolId,
    common: Option<UnitExpressionId>,
) -> Option<GuardedTransfer> {
    let ast = checker.parsed.ast();
    let plain = |id| static_output(checker, id).is_some() || scalar_write(checker, id, root);
    let mut guarded = None;
    let unit = |id| checker.unit_expression(id);
    let mut saw_common = false;
    for &id in tail {
        if common == Some(unit(id)) {
            if saw_common || guarded.is_some() {
                return None;
            }
            saw_common = true;
            continue;
        }
        if plain(id) {
            continue;
        }
        if guarded.is_some() {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(id).ok()?.payload()
        else {
            return None;
        };
        if checker.typed.expression_type(unit(*condition))
            != checker.typed.types().builtin(BuiltinType::Boolean)
            || checker.typed.expression_falls_through(unit(*condition)) != Some(true)
            || checker.ordinary_condition_outcomes(*condition) != (true, true)
            || !guard_condition(checker, *condition, root)
        {
            return None;
        }
        let (Statement::ControlBody { elements } | Statement::Block { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let (last, prefix) = elements.split_last()?;
        let expression = |id| {
            let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        // The current emitter authenticates the transfer in the taken SSA block
        // itself. A scalar write in the arm can split that block (e.g. checked
        // addition), so it needs a separate edge proof. Writes before/after the
        // authored guard are still permitted.
        if !prefix
            .iter()
            .copied()
            .all(|stmt| expression(stmt).is_some_and(|id| static_output(checker, id).is_some()))
        {
            return None;
        }
        let jump = expression(*last)?;
        let role = match ast.expressions().get(jump).ok()?.payload() {
            Expression::Continue { .. } => TransferExit::Continue,
            Expression::Break { .. } => TransferExit::Break,
            Expression::Return { value: None, .. } => TransferExit::Return,
            _ => return None,
        };
        guarded = Some(GuardedTransfer {
            control: unit(id),
            condition: unit(*condition),
            arm: UnitStatementId::new(checker.source_unit, *then_branch),
            jump: unit(jump),
            role,
        });
    }
    (saw_common == common.is_some())
        .then_some(guarded)
        .flatten()
}

fn guard_condition(checker: &Checker<'_>, expression: ExpressionId, root: UnitSymbolId) -> bool {
    if scalar(checker, expression, root) {
        return true;
    }
    let Ok(node) = checker.parsed.ast().expressions().get(expression) else {
        return false;
    };
    let supported = match node.payload() {
        Expression::Group { expression } => guard_condition(checker, *expression, root),
        Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } => guard_condition(checker, *operand, root),
        Expression::Binary {
            operator: BinaryOperator::Equal,
            left,
            right,
            ..
        } => scalar(checker, *left, root) && scalar(checker, *right, root),
        // A threshold compares the authored scalar values, not inferred loop trips.
        // The existing edge proof still authenticates both natural and taken exits.
        Expression::Binary {
            operator: BinaryOperator::GreaterEqual,
            left,
            right,
            ..
        } => {
            let int = checker.typed.types().builtin(BuiltinType::Int);
            int.is_some()
                && [*left, *right].into_iter().all(|operand| {
                    checker
                        .typed
                        .expression_type(checker.unit_expression(operand))
                        == int
                        && scalar(checker, operand, root)
                })
        }
        _ => false,
    };
    #[cfg(test)]
    super::tests::observe_guard_condition(checker.unit_expression(expression), supported);
    supported
}
