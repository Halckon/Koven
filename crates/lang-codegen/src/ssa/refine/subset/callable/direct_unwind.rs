//! Subset admission for the temporary that an unfinished call already borrows.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        ConstantMaterializationKind, LoanKind, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitLoanFact, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
    },
};

use super::Checker;
use crate::ssa::refine::RefineDropIndex;

impl Checker<'_, '_> {
    /// An admitted ordinary call may borrow a completed String while a later
    /// scalar argument either completes or returns from the caller. The same
    /// exact pending-temporary proof used by drop admission must hold on every
    /// recorded early edge, and the normal call must retire both loans before
    /// dropping the prefix. Grouping does not change the qualified owner.
    pub(super) fn completed_direct_prefix_unwind(
        &self,
        call: ExpressionId,
        values: &[ExpressionId],
    ) -> Option<()> {
        let inputs = self.inputs;
        let [first, later] = *values else { return None };
        let (call, first, later) = (self.id(call), self.id(first), self.id(later));
        let desc = inputs.typed.call(call)?;
        let ast = inputs.parsed.ast().expressions();
        let first_node = ast.get(first.expression()).ok()?;
        let later_node = ast.get(later.expression()).ok()?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let [a, b] = desc.arguments() else {
            return None;
        };
        if inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || desc.expression() != call
            || !matches!(desc.target(), UnitCallTarget::Declaration(_))
            || desc.receiver().is_some()
            || !desc.instance().type_arguments().is_empty()
            || desc.aborts()
            || desc.result_source() != CallableResultSource::Owned
            || !self.unit(desc.return_type())
            || !matches!(
                first_node.payload(),
                Expression::Group { .. } | Expression::Binary { .. }
            )
            || !matches!(
                ast.get(self.ungrouped(first.expression())).ok()?.payload(),
                Expression::Binary {
                    operator: lang_frontend::parser::BinaryOperator::Add,
                    ..
                }
            )
            || !matches!(later_node.payload(), Expression::If { .. })
            || inputs.typed.expression_type(first) != Some(string)
            || inputs.typed.expression_type(later) != Some(boolean)
            || inputs.typed.expression_falls_through(first) != Some(true)
            || inputs.typed.expression_falls_through(later) != Some(true)
            || ![(a, 0, string), (b, 1, boolean)]
                .into_iter()
                .all(|(arg, slot, ty)| {
                    arg.argument_index() == slot
                        && arg.parameter_index() == slot
                        && arg.mode() == ParameterMode::Borrow
                        && arg.parameter_type() == ty
                        && arg.category() == ExpressionCategory::Temporary
                        && !arg.crosses_thread()
                })
            || !inputs.owned.call_argument_completed(first)
            || !inputs.owned.call_argument_completed(later)
            || inputs.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }

        let index = inputs.drop_index?;
        let facts = inputs.owned.loans();
        let prefix = index.exact_call_loan(call, first, facts)?;
        let scalar = index.exact_call_loan(call, later, facts)?;
        if index.call_loan_count(call, facts) != 2
            || prefix.kind() != LoanKind::Shared
            || scalar.kind() != LoanKind::Shared
            || prefix.target() != &UnitLoanTarget::Temporary(first)
            || scalar.target() != &UnitLoanTarget::Temporary(later)
            || prefix.begin_span() != first_node.span()
        {
            return None;
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [end_scalar, end_prefix] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let (end_scalar, end_prefix) = (ends.get(*end_scalar)?, ends.get(*end_prefix)?);
        let [normal_drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let normal_drop = drops.get(*normal_drop)?;
        if end_scalar.loan() != scalar
            || end_prefix.loan() != prefix
            || end_scalar.preceding_drops() != 0
            || end_prefix.preceding_drops() != 0
            || end_scalar.preceding_call_loan_ends() != 0
            || end_prefix.preceding_call_loan_ends() != 1
            || normal_drop.target() != UnitDropTarget::Temporary(first)
            || normal_drop.value_origin() != first_node.span()
            || normal_drop.is_conditional_temporary()
        {
            return None;
        }

        let mut transfers = std::collections::BTreeSet::new();
        for &ordinal in index.direct_call_end_rows_for_call(call, ends) {
            let end = ends.get(ordinal)?;
            if end.point() == point {
                continue;
            }
            let UnitDropPoint::ControlTransfer(transfer) = end.point() else {
                return None;
            };
            if transfer.source_unit() != inputs.source_unit
                || end.loan() != prefix
                || !transfers.insert(transfer)
                || end.preceding_drops() != 0
                || end.preceding_call_loan_ends() != 0
            {
                return None;
            }
            let transfer_node = ast.get(transfer.expression()).ok()?;
            if !matches!(transfer_node.payload(), Expression::Return { .. })
                || !crate::ssa::unit_lower::span_contains(later_node.span(), transfer_node.span())
                || self.inside_lambda(transfer_node.span())
            {
                return None;
            }
            let [drop] = index.emission_rows(end.point(), drops) else {
                return None;
            };
            let drop = drops.get(*drop)?;
            if drop.target() != UnitDropTarget::Temporary(first)
                || !self.pending_direct_borrow_temporary(first, transfer, drop, prefix)
            {
                return None;
            }
        }
        (!transfers.is_empty()).then_some(())
    }

    /// Borrow returns can unwind a call when they preserve the incoming String loan.
    pub(in crate::ssa::refine::subset) fn pending_call_loans_end_on(
        &self,
        transfer: ExpressionId,
    ) -> bool {
        if self.inputs.carrier_return.is_some() {
            return false;
        }
        if self.inputs.borrow_return.is_none() {
            return true;
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(transfer) else {
            return false;
        };
        match node.payload() {
            Expression::Return { .. } => self.returns_from_string_entry(transfer),
            Expression::Break { .. } | Expression::Continue { .. } => {
                self.inputs.string_entry_source().is_some()
            }
            _ => false,
        }
    }

    /// The inner receiver has a separate loan even while an outer argument is pending.
    pub(in crate::ssa::refine::subset) fn pending_temporary_receiver(
        &self,
        owner: UnitExpressionId,
        transfer: UnitExpressionId,
        drop: &UnitDropFact,
    ) -> bool {
        let owned = self.inputs.owned;
        transfer.source_unit() == self.inputs.source_unit
            && self.inputs.typed.result_propagation(transfer).is_some()
            && !drop.is_conditional_temporary()
            && self.pending_call_loans_end_on(transfer.expression())
            && self
                .inputs
                .single_receiver_facts
                .and_then(|facts| facts.propagating_temporary_receiver(owned, transfer, owner))
                .is_some_and(|receiver| {
                    receiver.begin_span() == drop.value_origin()
                        && owned.call_may_dispatch(receiver.call()) == Some(true)
                        && self
                            .inputs
                            .source_plan
                            .call_site(self.inputs.source_token, receiver.call())
                            .is_some_and(|site| {
                                site.delegation().is_empty() && site.dispatch_key().is_some()
                            })
                })
    }

    /// Ordinary control exits end pending call loans before emitting any drops.
    pub(in crate::ssa::refine::subset) fn pending_direct_borrow_temporary(
        &self,
        owner: UnitExpressionId,
        transfer: UnitExpressionId,
        drop: &UnitDropFact,
        loan: &UnitLoanFact,
    ) -> bool {
        let call = loan.call();
        let argument = loan.argument();
        // A grouped constant borrows the inner materialized String owner.
        let origin = if argument == owner {
            Some(loan.begin_span())
        } else if argument.source_unit() == self.inputs.source_unit
            && owner.source_unit() == self.inputs.source_unit
            && self.ungrouped(argument.expression()) == owner.expression()
            && self.inputs.constant_owned.is_some_and(|owned| {
                owned
                    .materialization_at(owner)
                    .is_some_and(|plan| plan.kind() == ConstantMaterializationKind::StringTemporary)
            })
        {
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(owner.expression())
                .ok()
                .map(|node| node.span())
        } else {
            None
        };
        transfer.source_unit() == self.inputs.source_unit
            && loan.kind() == LoanKind::Shared
            && loan.target() == &UnitLoanTarget::Temporary(owner)
            && !drop.is_conditional_temporary()
            && Some(drop.value_origin()) == origin
            && self.inputs.owned.call_argument_completed(argument)
            && self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .is_some_and(|site| {
                    site.delegation().is_empty()
                        && self.inputs.owned.call_may_dispatch(call)
                            == Some(site.dispatch_key().is_some())
                })
            && (self.inputs.borrow_return.is_none()
                || self.inputs.typed.call(call).is_some_and(|descriptor| {
                    descriptor.receiver().is_some_and(|receiver| {
                        receiver.mode() == ParameterMode::Borrow
                            && matches!(
                                receiver.origin(),
                                UnitCallReceiverOrigin::Expression(receiver)
                                    if receiver.source_unit() == self.inputs.source_unit
                                        && self.object_name(receiver.expression())
                            )
                    })
                }))
            && self.pending_call_loans_end_on(transfer.expression())
            && (RefineDropIndex::ends_before_drops(
                self.inputs.drop_index,
                [
                    self.inputs.owned.direct_call_loan_ends(),
                    self.inputs.owned.class_result_argument_unwinds(),
                    self.inputs.owned.singleton_temporary_argument_unwinds(),
                ],
                transfer,
                loan,
            ) || self.inputs.typed.result_propagation(transfer).is_some()
                && self.inputs.single_receiver_facts.is_some_and(|facts| {
                    facts.propagation_ends_argument(self.inputs.owned, transfer, loan)
                }))
    }
}
