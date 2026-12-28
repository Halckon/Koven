//! Only the approved LP-X05 inert inner Break. No independent cleanup right.
use super::*;
use crate::ownership_checking::MixedLoopNestedBreak;

#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub(super) statement: StatementId,
    pub(super) condition: UnitExpressionId,
    pub(super) body: StatementId,
    pub(super) jump: UnitExpressionId,
    pub(super) output: UnitExpressionId,
    counter: UnitSymbolId,
    output_arg: ExpressionId,
    output_arg_span: Span,
}

fn counter(
    checker: &Checker<'_>,
    condition: ExpressionId,
    operator: BinaryOperator,
) -> Option<UnitSymbolId> {
    let ast = checker.parsed.ast();
    let Expression::Binary {
        operator: actual,
        left,
        right,
        ..
    } = ast.expressions().get(condition).ok()?.payload()
    else {
        return None;
    };
    let int = checker.typed.types().builtin(BuiltinType::Int)?;
    let boolean = checker.typed.types().builtin(BuiltinType::Boolean)?;
    if *actual != operator
        || checker
            .typed
            .expression_type(checker.unit_expression(condition))
            != Some(boolean)
        || ![condition, *left, *right].into_iter().all(|id| {
            checker
                .typed
                .expression_falls_through(checker.unit_expression(id))
                == Some(true)
        })
        || checker
            .typed
            .expression_type(checker.unit_expression(*left))
            != Some(int)
        || checker
            .typed
            .expression_type(checker.unit_expression(*right))
            != Some(int)
        || !matches!(
            ast.expressions().get(*left).ok()?.payload(),
            Expression::Name
        )
        || !matches!(
            ast.expressions().get(*right).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        )
        || checker.ordinary_condition_outcomes(condition) != (true, true)
    {
        return None;
    }
    let place = checker.place(*left).ok()??;
    (place.is_root()
        && checker.symbol_kind(place.root()) == Some(crate::name_resolution::SymbolKind::Variable))
    .then_some(place.root())
}

fn expression(checker: &Checker<'_>, stmt: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        checker.parsed.ast().statements().get(stmt).ok()?.payload()
    else {
        return None;
    };
    Some(*expression)
}

impl Site {
    fn checked(
        checker: &Checker<'_>,
        outer_condition: ExpressionId,
        statement: StatementId,
    ) -> Option<Self> {
        let ast = checker.parsed.ast();
        let Statement::While {
            condition, body, ..
        } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let root = counter(checker, outer_condition, BinaryOperator::Less)?;
        if counter(checker, *condition, BinaryOperator::Less) != Some(root) {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [output, jump] = elements.as_slice() else {
            return None;
        };
        let output = expression(checker, *output)?;
        let output_arg = static_output(checker, output)?;
        let output_arg_span = ast.expressions().get(output_arg).ok()?.span();
        let jump = expression(checker, *jump)?;
        let unit = checker.unit_expression(jump);
        if !matches!(
            ast.expressions().get(jump).ok()?.payload(),
            Expression::Break { .. }
        ) || checker.typed.expression_falls_through(unit) != Some(false)
        {
            return None;
        }
        Some(Self {
            statement,
            condition: checker.unit_expression(*condition),
            body: *body,
            jump: unit,
            output: checker.unit_expression(output),
            counter: root,
            output_arg,
            output_arg_span,
        })
    }

    pub(super) fn matches_body_rows(self, raw: &[PlannerDropFact]) -> bool {
        raw.is_empty()
            || raw
                == [PlannerDropFact::new(
                    PlannerDropPoint::CallReturn(self.output.expression()),
                    PlannerDropTarget::Temporary(self.output_arg),
                    self.output_arg_span,
                )]
    }

    pub(super) fn matches_guard(self, checker: &Checker<'_>, guard: GuardedTransfer) -> bool {
        guard.role == TransferExit::Continue
            && counter(checker, guard.condition.expression(), BinaryOperator::Equal)
                == Some(self.counter)
    }

    pub(super) fn receipt(
        self,
        source: crate::name_resolution::SourceUnitId,
    ) -> MixedLoopNestedBreak {
        MixedLoopNestedBreak::new(
            UnitStatementId::new(source, self.statement),
            self.condition,
            UnitStatementId::new(source, self.body),
            self.jump,
            self.output,
            self.counter,
        )
    }
}

// Existing expression-only tail is unchanged. Exclude only one source-
// authenticated inner site from the outer guard vocabulary, never arbitrary
// statements or an unobserved transfer.
pub(super) fn checked_tail(
    checker: &Checker<'_>,
    condition: ExpressionId,
    selected: ExpressionId,
    tail: &[StatementId],
    eligible: bool,
) -> Option<(Vec<ExpressionId>, Option<Site>)> {
    let mut expressions = Vec::with_capacity(tail.len());
    let mut nested = None;
    for &statement in tail {
        if let Some(id) = expression(checker, statement) {
            expressions.push(id);
            continue;
        }
        if !eligible || nested.is_some() {
            return None;
        }
        nested = Some(Site::checked(checker, condition, statement)?);
    }
    if let Some(site) = nested {
        let [toggle, increment, inner, outer_guard, final_output] = tail else {
            return None;
        };
        if *inner != site.statement
            || !original_counter_updates(checker, selected, site.counter, *toggle, *increment)
        {
            return None;
        }
        static_output(checker, expression(checker, *final_output)?)?;
        let next = expression(checker, *outer_guard)?;
        // This exact site is immediately before the existing outer guard.
        let Expression::If {
            condition: guard, ..
        } = checker.parsed.ast().expressions().get(next).ok()?.payload()
        else {
            return None;
        };
        if counter(checker, *guard, BinaryOperator::Equal) != Some(site.counter) {
            return None;
        }
    }
    Some((expressions, nested))
}

// The original two scalar writes remain exactly toggle and one increment.
fn original_counter_updates(
    checker: &Checker<'_>,
    selected: ExpressionId,
    counter: UnitSymbolId,
    toggle: StatementId,
    increment: StatementId,
) -> bool {
    let checked = (|| {
        let ast = checker.parsed.ast();
        let name = |id| {
            if !matches!(ast.expressions().get(id).ok()?.payload(), Expression::Name) {
                return None;
            }
            let place = checker.place(id).ok()??;
            place.is_root().then_some(place.root())
        };
        let choose = name(selected)?;
        let assignment = |stmt| {
            let id = expression(checker, stmt)?;
            let Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } = ast.expressions().get(id).ok()?.payload()
            else {
                return None;
            };
            let row = checker.typed.assignment(checker.unit_expression(id))?;
            (row.falls_through() && row.value() == checker.unit_expression(*value))
                .then_some((name(*target)?, *value))
        };
        let (destination, not) = assignment(toggle)?;
        let Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } = ast.expressions().get(not).ok()?.payload()
        else {
            return None;
        };
        let (target, add) = assignment(increment)?;
        let Expression::Binary {
            operator: BinaryOperator::Add,
            left,
            right,
            ..
        } = ast.expressions().get(add).ok()?.payload()
        else {
            return None;
        };
        let literal = ast.expressions().get(*right).ok()?;
        let Expression::Literal(LiteralKind::Integer(kind)) = literal.payload() else {
            return None;
        };
        let raw = checker.sources.slice(literal.span()).ok()?;
        (destination == choose
            && name(*operand) == Some(choose)
            && target == counter
            && name(*left) == Some(counter)
            && crate::type_checking::integer_literal_magnitude(raw, *kind) == Some(1))
        .then_some(())
    })();
    checked.is_some()
}

impl Watch {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn begin_nested_break(
        &mut self,
        statement: StatementId,
        condition: ExpressionId,
        body: StatementId,
        boundaries: &[usize],
        state: &ValueState,
    ) -> bool {
        self.outer
            .as_mut()
            .is_some_and(|outer| outer.begin_inner(statement, condition, body, boundaries, state))
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish_nested_break_body(
        &mut self,
        statement: StatementId,
        reached: bool,
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if let Some(outer) = self.outer.as_mut() {
            outer.finish_inner_body(statement, reached, state, raw);
        }
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish_nested_break_exit(
        &mut self,
        statement: StatementId,
        boundaries: &[usize],
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if let Some(outer) = self.outer.as_mut() {
            outer.finish_inner_exit(statement, boundaries, state, raw);
        }
    }
}
