//! Authenticate the exact resource generation seen by an ordinary shared call.

use super::{
    BuiltinType, Checker, Expression, OwnedValue, ParameterMode, Preparation, UnitCallTarget,
    UnitExpressionId, ValueState,
};
use crate::{
    ownership_checking::{LoanKind, UnitCallArgumentOwnershipKind, UnitLoanFact, UnitLoanTarget},
    type_checking::CallableResultSource,
};

impl Preparation {
    // Called only when the real pending shared token was removed at CallReturn.
    pub(in super::super) fn record_resource_observation(
        &mut self,
        checker: &Checker<'_>,
        loan: &UnitLoanFact,
        state: &ValueState,
    ) -> Option<()> {
        let UnitLoanTarget::Place(place) = loan.target() else {
            return None;
        };
        let root = place.root();
        if loan.kind() != LoanKind::Shared || !place.is_root() || checker.constant_control {
            return None;
        }
        let call = loan.call();
        let argument = loan.argument();
        let owner = state.values.get(state.position(root)?)?;
        let typed = checker.typed;
        let descriptor = typed.call(call)?;
        let [parameter] = descriptor.arguments() else {
            return None;
        };
        let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        if !checker.diagnostics.is_empty()
            || [
                call.source_unit(),
                argument.source_unit(),
                root.source_unit(),
            ] != [checker.source_unit; 3]
            || checker.call_dispatch.get(&call) != Some(&true)
            || !checker.entered_calls.contains(&call)
            || !checker.completed_arguments.contains(&argument)
            || !matches!(descriptor.target(), UnitCallTarget::Declaration(_))
            || descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || Some(descriptor.return_type()) != typed.types().builtin(BuiltinType::Unit)
            || parameter.argument_index() != 0
            || parameter.parameter_index() != 0
            || parameter.mode() != ParameterMode::Borrow
            || parameter.crosses_thread()
            || Some(parameter.parameter_type()) != typed.symbol_type(root)
            || typed.is_resource_type(parameter.parameter_type()) != Some(true)
            || contract.call() != call
            || contract.argument() != argument
            || contract.parameter_index() != 0
            || contract.parameter_type() != parameter.parameter_type()
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.crosses_thread()
            || loan.parameter_span() != contract.parameter_span()
            || loan.begin_span() != contract.loan_begin_span()
            || loan.end_span() != contract.call_span()
            || !matches!(
                checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(argument.expression())
                    .ok()?
                    .payload(),
                Expression::Name
            )
            || checker.place(argument.expression()).ok()?? != *place
        {
            return None;
        }
        self.observations
            .entry(call)
            .and_modify(|entry| *entry = None)
            .or_insert_with(|| Some(owner.clone()));
        Some(())
    }
}

#[derive(Clone, Copy)]
pub(super) struct MemberObservationSite {
    pub(super) call: UnitExpressionId,
    pub(super) propagation: UnitExpressionId,
}

impl Preparation {
    pub(in super::super) fn record_member_return(
        &mut self,
        checker: &Checker<'_>,
        fact: &crate::ownership_checking::UnitReceiverOwnershipFact,
        owners: &[super::OwnedValue],
    ) -> Option<()> {
        use crate::ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget};
        use crate::type_checking::UnitCallReceiverOrigin;
        let [owner] = owners else { return None };
        let call = fact.call();
        let desc = checker.typed.call(call)?;
        let receiver = desc.receiver()?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let UnitCallReceiverOrigin::Expression(source) = fact.source() else {
            return None;
        };
        if checker.constant_control
            || !checker.diagnostics.is_empty()
            || call.source_unit() != checker.source_unit
            || source.source_unit() != checker.source_unit
            || owner.symbol.source_unit() != checker.source_unit
            || !checker.entered_calls.contains(&call)
            || checker.call_dispatch.get(&call) != Some(&true)
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || receiver.mode() != ParameterMode::Borrow
            || receiver.ty() != fact.receiver_type()
            || checker.typed.symbol_type(owner.symbol) != Some(receiver.ty())
            || receiver.origin() != fact.source()
            || !place.is_root()
            || place.root() != owner.symbol
            || checker.place(source.expression()).ok()?? != *place
            || !matches!(desc.target(), UnitCallTarget::Symbol(_))
            || !desc.arguments().is_empty()
            || desc.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        self.member_returns
            .entry(call)
            .and_modify(|entry| *entry = None)
            .or_insert_with(|| Some(owner.clone()));
        Some(())
    }

    pub(in super::super) fn record_member_error_exit(
        &mut self,
        checker: &Checker<'_>,
        expression: crate::ast::ExpressionId,
        continuing: &ValueState,
        appended: &[super::PlannerDropFact],
    ) -> Option<()> {
        let propagation = checker.unit_expression(expression);
        let call = checker.typed.result_propagation(propagation)?.operand();
        let owner = self.member_returns.remove(&call)??;
        let [current] = continuing.values.as_slice() else {
            return None;
        };
        let point = super::PlannerDropPoint::ControlTransfer(expression);
        let expected = super::PlannerDropFact::new(
            point,
            super::PlannerDropTarget::Named(owner.symbol),
            owner.origin,
        );
        if current != &owner
            || continuing.pending_loans.iter().any(|pending| {
                matches!(&pending.0,
                    crate::ownership_checking::UnitIterationCleanupAction::EndReceiverLoan(row)
                        if row.call() == call)
            })
            || appended != [expected]
        {
            return None;
        }
        self.member_error_exits
            .entry(propagation)
            .and_modify(|entry| *entry = None)
            .or_insert(Some((call, owner)));
        Some(())
    }
}

impl Preparation {
    pub(super) fn refuses_member_observation(
        &self,
        member: Option<MemberObservationSite>,
        incoming: &ValueState,
        earlier: &OwnedValue,
    ) -> bool {
        member.is_some_and(|member| {
            incoming.values.len() != 1
                || self
                    .member_error_exits
                    .get(&member.propagation)
                    .and_then(Option::as_ref)
                    .is_none_or(|(call, owner)| *call != member.call || owner != earlier)
        })
    }
}
