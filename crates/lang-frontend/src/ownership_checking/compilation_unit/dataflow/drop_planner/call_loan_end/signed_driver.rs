//! The exact R03 signed Int literal argument of a direct Borrow(Int,String)
//! driver call. Observe an actual normal pending token and its existing ordered
//! cleanup; this neither widens arithmetic nor invents a receipt.
use super::{Action, DropPlanner, PlannerDropPoint, UnitLoanFact, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind, UnitDropTarget,
        UnitLoanTarget,
    },
    parser::{Expression, IntegerLiteralKind, LiteralKind, PrefixOperator, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallTarget, UnitCallableTarget, UnitExpressionId, integer_literal_magnitude,
    },
};
use std::collections::{BTreeMap, BTreeSet};

type Pair = [UnitCallArgumentOwnershipContract; 2];
type Row<'a> = (usize, &'a Action);

impl DropPlanner<'_, '_> {
    fn signed_driver_contracts(&self, call: UnitExpressionId) -> Option<Pair> {
        let checker = self.checker;
        let typed = checker.typed;
        if call.source_unit() != checker.source_unit
            || checker.call_dispatch.get(&call) != Some(&true)
            || !checker.entered_calls.contains(&call)
            || typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let int = typed.types().builtin(BuiltinType::Int)?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let desc = typed.call(call)?;
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        let decl = checker.names.index().declarations().get(target.index())?;
        let signature = typed.signatures().declaration(target)?.callable()?;
        let [first_formal, second_formal] = signature.parameters() else {
            return None;
        };
        let [first_map, second_map] = desc.arguments() else {
            return None;
        };
        let contracts: Pair = checker
            .contracts_by_call
            .get(&call)?
            .as_slice()
            .try_into()
            .ok()?;
        let nodes = checker.parsed.ast().expressions();
        let node = nodes.get(call.expression()).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [first, second] = arguments.as_slice() else {
            return None;
        };
        let callee = nodes.get(*callee).ok()?;
        let [reference] = checker
            .names
            .references_at(checker.source_unit, callee.span())
        else {
            return None;
        };
        if decl.id() != target
            || decl.source_unit() != checker.source_unit
            || decl.kind() != SymbolKind::Function
            || decl.name_span().source_id() != checker.parsed.source_id()
            || !matches!(callee.payload(), Expression::Name)
            || reference.target() != &UnitReferenceTarget::Declaration(target)
            || signature.target() != UnitCallableTarget::Declaration(target)
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.has_body()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != int
            || signature.result_source() != CallableResultSource::Owned
            || desc.expression() != call
            || desc.return_type() != int
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.result_source() != CallableResultSource::Owned
            || desc.borrow_return().is_some()
            || !desc.instance().type_arguments().is_empty()
            || !type_arguments.is_empty()
            || typed.copyability(int) != Copyability::Copyable
        {
            return None;
        }
        let first_node = nodes.get(first.value).ok()?;
        let Expression::Prefix {
            operator: PrefixOperator::Minus,
            operand,
            ..
        } = first_node.payload()
        else {
            return None;
        };
        let literal = nodes.get(*operand).ok()?;
        let Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) =
            literal.payload()
        else {
            return None;
        };
        let magnitude = integer_literal_magnitude(
            checker.sources.slice(literal.span()).ok()?,
            IntegerLiteralKind::Unsuffixed,
        )?;
        // The signed-literal type checker records the inner literal type directly.
        // Normal fallthrough is attached to the evaluated outer prefix below.
        if magnitude > (i32::MAX as u128 + 1)
            || typed.expression_type(checker.unit_expression(*operand)) != Some(int)
            || !matches!(nodes.get(second.value).ok()?.payload(), Expression::String { parts, .. } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            return None;
        }
        for (index, (arg, mapping, formal, ty)) in [
            (first, first_map, first_formal, int),
            (second, second_map, second_formal, string),
        ]
        .into_iter()
        .enumerate()
        {
            let contract = contracts[index];
            let id = checker.unit_expression(arg.value);
            let span = nodes.get(arg.value).ok()?.span();
            if arg.mode_marker.is_some()
                || arg.named_prefix.is_some()
                || formal.mode() != ParameterMode::Borrow
                || formal.ty() != ty
                || formal
                    .symbol()
                    .is_none_or(|symbol| symbol.source_unit() != checker.source_unit)
                || mapping.argument_index() != index
                || mapping.parameter_index() != index
                || mapping.mode() != ParameterMode::Borrow
                || mapping.parameter_type() != ty
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.crosses_thread()
                || contract.call() != call
                || contract.argument() != id
                || contract.parameter_index() != index
                || contract.parameter_type() != ty
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.category() != ExpressionCategory::Temporary
                || contract.crosses_thread()
                || contract.parameter_span() != Some(formal.span())
                || contract.argument_span() != span
                || contract.loan_begin_span() != span
                || contract.call_span() != node.span()
                || !checker.completed_arguments.contains(&id)
                || typed.expression_type(id) != Some(ty)
                || typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || typed.expression_falls_through(id) != Some(true)
            {
                return None;
            }
        }
        Some(contracts)
    }

    fn signed_driver_matches(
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
            && self.direct_call_for_loan(loan, LoanKind::Shared).is_some()
    }

    pub(super) fn signed_driver_normal_end(
        &self,
        call: ExpressionId,
        state: &ValueState,
    ) -> Option<UnitLoanFact> {
        let [scalar, text] = self.signed_driver_contracts(self.checker.unit_expression(call))?;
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
        (self.signed_driver_matches(first, scalar)
            && self.signed_driver_matches(second, text)
            && first_begin.precedes(second_begin)
            && owner.holds_borrowed_temporary(call, text.argument().expression())
            && owner.loop_depth == 0
            && self.completed_string_argument(second))
        .then(|| first.clone())
    }

    fn signed_driver_cleanup(&self, point: PlannerDropPoint, rows: &[Row<'_>]) -> Option<usize> {
        let PlannerDropPoint::CallReturn(call) = point else {
            return None;
        };
        let [
            (_, Action::EndCallLoan(second)),
            (ordinal, Action::EndCallLoan(first)),
            (_, Action::Drop(drop)),
        ] = rows
        else {
            return None;
        };
        let [scalar, text] = self.signed_driver_contracts(self.checker.unit_expression(call))?;
        (self.signed_driver_matches(first, scalar)
            && self.signed_driver_matches(second, text)
            && self.completed_string_argument(second)
            && drop.point() == point.into_unit(self.checker.source_unit)
            && drop.target() == UnitDropTarget::Temporary(text.argument())
            && drop.value_origin() == second.begin_span()
            && !drop.is_conditional_temporary())
        .then_some(*ordinal)
    }

    pub(super) fn signed_driver_cleanup_ordinals(&self) -> BTreeSet<usize> {
        // Each planner owns one source AST; the stable index preserves the
        // exact ExpressionId and ordered per-call action rows.
        let mut points = BTreeMap::<usize, (ExpressionId, Vec<_>)>::new();
        for (ordinal, ((point, action), _)) in
            self.iteration_actions.iter_direct_call_ends().enumerate()
        {
            let PlannerDropPoint::CallReturn(call) = *point else {
                continue;
            };
            let (_, rows) = points
                .entry(call.index())
                .or_insert_with(|| (call, Vec::new()));
            // Four means an extra or duplicate action; never drop it from the proof.
            if rows.len() < 4 {
                rows.push((ordinal, action));
            }
        }
        let mut accepted = BTreeSet::new();
        for (_, (call, rows)) in points {
            let point = PlannerDropPoint::CallReturn(call);
            if let Some(ordinal) = self.signed_driver_cleanup(point, &rows) {
                #[cfg(test)]
                {
                    let [b, a, drop] = rows.as_slice() else {
                        unreachable!()
                    };
                    assert!(
                        self.signed_driver_cleanup(point, &[*b, *a, *a, *drop])
                            .is_none()
                    );
                    assert!(
                        self.signed_driver_cleanup(point, &[*a, *b, *drop])
                            .is_none()
                    );
                    assert!(self.signed_driver_cleanup(point, &[*b, *a]).is_none());
                }
                accepted.insert(ordinal);
            }
        }
        accepted
    }
}
