//! Exact cleanup receipts for a completed String concat prefix followed by
//! a conditional scalar argument. No source shape alone publishes an end.
use super::{Action, DropPlanner, PlannerDropPoint, UnitLoanFact, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind, UnitDropTarget,
        UnitLoanTarget,
    },
    parser::{BinaryOperator, Expression, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallTarget, UnitExpressionId,
    },
};
use std::collections::{BTreeMap, BTreeSet};

type Pair = [UnitCallArgumentOwnershipContract; 2];

impl DropPlanner<'_, '_> {
    fn concat_prefix_contracts(&self, call: UnitExpressionId) -> Option<Pair> {
        let checker = self.checker;
        let typed = checker.typed;
        if call.source_unit() != checker.source_unit
            || !checker.entered_calls.contains(&call)
            || checker.call_dispatch.get(&call) != Some(&true)
        {
            return None;
        }
        let descriptor = typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let declaration = checker.names.index().declarations().get(target.index())?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let boolean = typed.types().builtin(BuiltinType::Boolean)?;
        let unit = typed.types().builtin(BuiltinType::Unit)?;
        if declaration.source_unit() != checker.source_unit
            || declaration.kind() != SymbolKind::Function
            || descriptor.expression() != call
            || descriptor.receiver().is_some()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.return_type() != unit
        {
            return None;
        }
        let nodes = checker.parsed.ast().expressions();
        let call_node = nodes.get(call.expression()).ok()?;
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return None;
        };
        let [first, second] = arguments.as_slice() else {
            return None;
        };
        let contracts: Pair = checker
            .contracts_by_call
            .get(&call)?
            .as_slice()
            .try_into()
            .ok()?;
        let [first_mapping, second_mapping] = descriptor.arguments() else {
            return None;
        };
        for (index, (argument, contract, mapping, ty)) in [
            (first, contracts[0], first_mapping, string),
            (second, contracts[1], second_mapping, boolean),
        ]
        .into_iter()
        .enumerate()
        {
            let id = checker.unit_expression(argument.value);
            let span = nodes.get(argument.value).ok()?.span();
            if argument.named_prefix.is_some()
                || argument.mode_marker.is_some()
                || contract.call() != call
                || contract.argument() != id
                || contract.parameter_index() != index
                || contract.parameter_type() != ty
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.crosses_thread()
                || contract.category() != ExpressionCategory::Temporary
                || contract.parameter_span().is_none()
                || contract.call_span() != call_node.span()
                || contract.argument_span() != span
                || contract.loan_begin_span() != span
                || mapping.argument_index() != index
                || mapping.parameter_index() != index
                || mapping.parameter_type() != ty
                || mapping.mode() != ParameterMode::Borrow
                || mapping.crosses_thread()
                || mapping.category() != ExpressionCategory::Temporary
                || typed.expression_type(id) != Some(ty)
                || typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || typed.expression_falls_through(id) != Some(true)
            {
                return None;
            }
        }
        if !self.is_move_only_temporary(first.value)
            || typed.copyability(boolean) != Copyability::Copyable
            || checker.constant_temporary_origin(first.value).is_some()
        {
            return None;
        }
        let mut expression = first.value;
        // Group is transparent for recognizing the checked operation, not for
        // identifying the actual outer loan owner or its cleanup span.
        loop {
            let id = checker.unit_expression(expression);
            if typed.expression_type(id) != Some(string)
                || typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || typed.expression_falls_through(id) != Some(true)
            {
                return None;
            }
            let node = nodes.get(expression).ok()?;
            if let Expression::Group { expression: inner } = node.payload() {
                expression = *inner;
            } else {
                break;
            }
        }
        let Expression::Binary {
            left,
            operator: BinaryOperator::Add,
            right,
            ..
        } = *nodes.get(expression).ok()?.payload()
        else {
            return None;
        };
        // Keep this receipt slice local to a completed concat of literal String
        // operands. Effectful/computed operands need their own lifetime proof.
        for operand in [left, right] {
            let id = checker.unit_expression(operand);
            if typed.expression_type(id) != Some(string)
                || typed.expression_falls_through(id) != Some(true)
                || !matches!(nodes.get(operand).ok()?.payload(),
                    Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
            {
                return None;
            }
        }
        if !matches!(
            nodes.get(second.value).ok()?.payload(),
            Expression::If {
                else_branch: Some(_),
                ..
            }
        ) {
            return None;
        }
        Some(contracts)
    }

    fn concat_prefix_loan_matches(
        &self,
        loan: &UnitLoanFact,
        contract: UnitCallArgumentOwnershipContract,
    ) -> bool {
        loan.call() == contract.call()
            && loan.argument() == contract.argument()
            && loan.kind() == LoanKind::Shared
            && loan.target() == &UnitLoanTarget::Temporary(contract.argument())
            && loan.begin_span() == contract.loan_begin_span()
            && loan.end_span() == contract.call_span()
            && loan.parameter_span() == contract.parameter_span()
            && self.checker.completed_arguments.contains(&loan.argument())
            && self.direct_call_for_loan(loan, LoanKind::Shared).is_some()
    }

    /// Normal return retires the two actual acquisitions, in reverse order.
    /// The pair is discovered once, before either token has been removed.
    pub(super) fn concat_prefix_normal_ends(
        &self,
        call: ExpressionId,
        state: &ValueState,
    ) -> Option<[UnitLoanFact; 2]> {
        let [prefix, later] = self.concat_prefix_contracts(self.checker.unit_expression(call))?;
        if !self.loop_boundaries.is_empty()
            || !state.iterations.is_empty()
            || state.lambda.is_some()
            || !state.pending_borrow_results.is_empty()
        {
            return None;
        }
        let [
            super::super::model::PendingLoan(Action::EndCallLoan(first), 0, Some(first_begin)),
            super::super::model::PendingLoan(Action::EndCallLoan(second), 0, Some(second_begin)),
        ] = state.pending_loans.as_slice()
        else {
            return None;
        };
        let [owner] = state.pending_temporaries.as_slice() else {
            return None;
        };
        if self.concat_prefix_loan_matches(first, prefix)
            && self.completed_string_argument(first)
            && self.concat_prefix_loan_matches(second, later)
            && first_begin.precedes(second_begin)
            && owner.holds_borrowed_temporary(call, prefix.argument().expression())
            && owner.loop_depth == 0
        {
            Some([first.clone(), second.clone()])
        } else {
            None
        }
    }

    fn concat_prefix_is_return(
        &self,
        point: PlannerDropPoint,
        later: UnitCallArgumentOwnershipContract,
    ) -> Option<()> {
        let PlannerDropPoint::ControlTransfer(exit) = point else {
            return None;
        };
        let ast = self.checker.parsed.ast();
        let returned = ast.expressions().get(exit).ok()?;
        let Expression::If { then_branch, .. } = *ast
            .expressions()
            .get(later.argument().expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let branch = ast.statements().get(then_branch).ok()?.span();
        let returned_span = returned.span();
        (matches!(returned.payload(), Expression::Return { value: None, .. })
            && branch.source_id() == returned_span.source_id()
            && branch.start() <= returned_span.start()
            && returned_span.end() <= branch.end())
        .then_some(())
    }

    /// Certify only actual cleanup records, with all actions on each point
    /// checked in order. No descriptor-only loan end or ordinal is invented.
    pub(super) fn concat_prefix_cleanup_ordinals(&self) -> BTreeSet<usize> {
        let mut points = BTreeMap::<_, Vec<_>>::new();
        for (ordinal, ((point, action), _)) in
            self.iteration_actions.iter_direct_call_ends().enumerate()
        {
            let key = match point {
                PlannerDropPoint::CallReturn(call) => (false, call.index()),
                PlannerDropPoint::ControlTransfer(exit) => (true, exit.index()),
                _ => continue,
            };
            // Four rows already exceed either admitted complete sequence.
            let rows = points.entry(key).or_default();
            if rows.len() < 4 {
                rows.push((ordinal, *point, action));
            }
        }
        let mut authenticated = BTreeSet::new();
        for rows in points.values() {
            let (first_ordinal, point, first, drop, normal_later) = match rows.as_slice() {
                [
                    (later_ordinal, at, Action::EndCallLoan(later)),
                    (first_ordinal, _, Action::EndCallLoan(first)),
                    (_, _, Action::Drop(drop)),
                ] if *at == PlannerDropPoint::CallReturn(first.call().expression()) => (
                    *first_ordinal,
                    *at,
                    first,
                    drop,
                    Some((*later_ordinal, later)),
                ),
                [
                    (
                        first_ordinal,
                        at @ PlannerDropPoint::ControlTransfer(_),
                        Action::EndCallLoan(first),
                    ),
                    (_, _, Action::Drop(drop)),
                ] => (*first_ordinal, *at, first, drop, None),
                _ => continue,
            };
            let Some([prefix, later]) = self.concat_prefix_contracts(first.call()) else {
                continue;
            };
            if !self.concat_prefix_loan_matches(first, prefix)
                || !self.completed_string_argument(first)
                || drop.point() != point.into_unit(self.checker.source_unit)
                || drop.target() != UnitDropTarget::Temporary(prefix.argument())
                || drop.value_origin() != first.begin_span()
                || drop.is_conditional_temporary()
            {
                continue;
            }
            if let Some((ordinal, second)) = normal_later {
                if !self.concat_prefix_loan_matches(second, later) {
                    continue;
                }
                authenticated.insert(ordinal);
            } else if self.concat_prefix_is_return(point, later).is_none() {
                continue;
            }
            authenticated.insert(first_ordinal);
        }
        authenticated
    }
}
