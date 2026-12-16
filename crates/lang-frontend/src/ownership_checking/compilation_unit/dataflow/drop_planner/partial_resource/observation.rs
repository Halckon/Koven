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

pub(super) struct MemberReturn {
    receiver: super::UnitSymbolId,
    // At most two explicit owners. A conditional/null-backed peer needs a
    // different proof, not an invented ordinary row.
    owners: [Option<OwnedValue>; 2],
}

impl MemberReturn {
    fn owner(&self) -> Option<&OwnedValue> {
        self.owners
            .iter()
            .flatten()
            .find(|owner| owner.symbol == self.receiver)
    }

    fn owners(&self) -> impl DoubleEndedIterator<Item = &OwnedValue> {
        self.owners.iter().flatten()
    }

    fn matches_error_rows(
        &self,
        point: super::PlannerDropPoint,
        continuing: &[OwnedValue],
        appended: &[super::PlannerDropFact],
    ) -> bool {
        self.owners().eq(continuing)
            && appended
                .iter()
                .copied()
                .eq(self.owners().rev().map(|owner| {
                    super::PlannerDropFact::new(
                        point,
                        super::PlannerDropTarget::Named(owner.symbol),
                        owner.origin,
                    )
                }))
    }
}

pub(super) struct MemberErrorExit {
    call: UnitExpressionId,
    snapshot: MemberReturn,
    drops: [Option<super::PlannerDropFact>; 2],
    acquired: Option<OwnedValue>,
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
        let call = fact.call();
        let desc = checker.typed.call(call)?;
        let receiver = desc.receiver()?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let UnitCallReceiverOrigin::Expression(source) = fact.source() else {
            return None;
        };
        let owner = match owners {
            [owner] if owner.symbol == place.root() => owner,
            [first, second]
                if first.symbol != second.symbol
                    && first.declaration.source_id() == second.declaration.source_id()
                    && first.declaration.start() < second.declaration.start()
                    && first.scope_depth == second.scope_depth
                    && [first, second].iter().all(|owner| {
                        checker
                            .typed
                            .symbol_type(owner.symbol)
                            .is_some_and(|ty| checker.typed.is_resource_type(ty) == Some(true))
                    }) =>
            {
                [first, second]
                    .into_iter()
                    .find(|owner| owner.symbol == place.root())?
            }
            _ => return None,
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
            .or_insert_with(|| {
                Some(MemberReturn {
                    receiver: owner.symbol,
                    owners: [owners.first().cloned(), owners.get(1).cloned()],
                })
            });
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
        let result = checker.typed.result_propagation(propagation)?;
        let call = result.operand();
        let snapshot = self.member_returns.remove(&call)??;
        let point = super::PlannerDropPoint::ControlTransfer(expression);
        if snapshot.owners[1].is_some()
            && (checker.typed.is_resource_type(result.success_type()) != Some(true)
                || checker.typed.copyability(result.operand_carrier())
                    != crate::type_checking::Copyability::MoveOnly)
            || !snapshot.matches_error_rows(point, &continuing.values, appended)
            || continuing.pending_loans.iter().any(|pending| {
                matches!(&pending.0,
                    crate::ownership_checking::UnitIterationCleanupAction::EndReceiverLoan(row)
                        if row.call() == call)
            })
        {
            return None;
        }
        self.member_error_exits
            .entry(propagation)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(MemberErrorExit {
                call,
                snapshot,
                drops: [appended.first().copied(), appended.get(1).copied()],
                acquired: None,
            }));
        Some(())
    }
}

impl Preparation {
    // Called only after an immutable MoveOnly binding is actually installed.
    // A successful extraction must preserve both older owner generations;
    // it must not return either old slot or a pre-existing owner identity.
    pub(in super::super) fn record_member_acquisition_binding(
        &mut self,
        checker: &Checker<'_>,
        propagation: UnitExpressionId,
        symbol: super::UnitSymbolId,
        state: &ValueState,
    ) {
        let suffix = self
            .suffix_site()
            .is_some_and(|site| site.acquire == propagation);
        let Some(entry) = self.member_error_exits.get_mut(&propagation) else {
            return;
        };
        let Some(row) = entry else { return };
        if row.snapshot.owners[1].is_none() {
            if suffix
                && let ([outer, newborn], Some(prior)) =
                    (state.values.as_slice(), row.snapshot.owner())
                && newborn.symbol == symbol
                && newborn.symbol != outer.symbol
                && outer == prior
                && outer.indexed_generation.is_none()
                && newborn.indexed_generation.is_none()
                && row.acquired.is_none()
                && checker
                    .typed
                    .result_propagation(propagation)
                    .is_some_and(|desc| {
                        checker.typed.symbol_type(symbol) == Some(desc.success_type())
                            && checker.typed.is_resource_type(desc.success_type()) == Some(true)
                    })
            {
                row.acquired = Some(newborn.clone());
            }
            return;
        }
        let proven = (|| {
            let result = checker.typed.result_propagation(propagation)?;
            let [first, second, newborn] = state.values.as_slice() else {
                return None;
            };
            // The ordinary planner may not observe rich transport IDs.
            // Do not synthesize them; match the actual installed fresh lexical
            // generation, its proven Result payload type, and unchanged peers.
            (row.acquired.is_none()
                && [first, second].iter().all(|old| {
                    (old.owner.is_none() || old.owner != newborn.owner)
                        && old.symbol != newborn.symbol
                        && old.scope_depth == newborn.scope_depth
                        && old.declaration.source_id() == newborn.declaration.source_id()
                        && old.declaration.start() < newborn.declaration.start()
                })
                && row.snapshot.owners().eq([first, second])
                && newborn.symbol == symbol
                && newborn.origin == newborn.declaration
                && checker.typed.symbol_type(symbol) == Some(result.success_type()))
            .then(|| newborn.clone())
        })();
        if let Some(newborn) = proven {
            row.acquired = Some(newborn);
        } else {
            *entry = None;
        }
    }
}

impl Preparation {
    pub(super) fn refuses_member_observation(
        &self,
        member: Option<MemberObservationSite>,
        earlier: &OwnedValue,
    ) -> bool {
        member.is_some_and(|member| {
            self.member_error_exits
                .get(&member.propagation)
                .and_then(Option::as_ref)
                .is_none_or(|row| {
                    row.call != member.call
                        || row.snapshot.owners[1].is_some()
                        || row.snapshot.owner() != Some(earlier)
                })
        })
    }

    pub(super) fn third_acquisition_drops(
        &self,
        checker: &Checker<'_>,
        site: MemberObservationSite,
        edge: &super::PartialResourceEdges,
        late_peers: bool,
    ) -> Option<[crate::ownership_checking::UnitDropFact; 2]> {
        let observed = self.member_error_exits.get(&site.propagation)?.as_ref()?;
        let [Some(first), Some(second)] = observed.drops else {
            return None;
        };
        let matches_generations = if let Some(column) = &edge.additional {
            let [first] = edge.unaffected.as_slice() else {
                return None;
            };
            observed.acquired.as_ref() == Some(&column.retained)
                && observed.snapshot.owners().eq([first, &edge.retained])
        } else if late_peers {
            let [b, c] = edge.unaffected.as_slice() else {
                return None;
            };
            observed.acquired.as_ref() == Some(c)
                && observed.snapshot.owners().eq([&edge.retained, b])
        } else {
            observed.acquired.as_ref() == Some(&edge.retained)
                && observed.snapshot.owners().eq(&edge.unaffected)
        };
        (observed.call == site.call && matches_generations)
            .then(|| [first, second].map(|row| row.into_unit(checker.source_unit)))
    }

    pub(super) fn inter_acquisition_drop(
        &self,
        checker: &Checker<'_>,
        observation: MemberObservationSite,
        second: crate::ownership_checking::UnitDropFact,
    ) -> Option<crate::ownership_checking::UnitDropFact> {
        let observed = self
            .member_error_exits
            .get(&observation.propagation)?
            .as_ref()?;
        let [Some(drop), None] = observed.drops else {
            return None;
        };
        let drop = drop.into_unit(checker.source_unit);
        (observed.call == observation.call
            && drop.target() == second.target()
            && drop.value_origin() == second.value_origin())
        .then_some(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn borrowed_receiver_acquisition_err_keeps_exact_prior_peers() {
        let fixture = Fixture::new(&[(
            "main.ko",
            r#"fun run(): Unit { val a = "A"; val b = "B"; val c = "C"; println(a) }"#,
        )]);
        let span = |text| {
            fixture.parsed[0]
                .ast()
                .expressions()
                .get(fixture.expression(0, text))
                .unwrap()
                .span()
        };
        let owner = |name, text| OwnedValue {
            indexed_generation: None,
            owner: None,
            symbol: fixture.local(0, name),
            origin: span(text),
            declaration: span(text),
            scope_depth: 1,
        };
        let a = owner("a", r#""A""#);
        let b = owner("b", r#""B""#);
        let c = owner("c", r#""C""#);
        let control = fixture.expression(0, "println(a)");
        let point = super::super::PlannerDropPoint::ControlTransfer(control);
        let row = |owner: &OwnedValue| {
            super::super::PlannerDropFact::new(
                point,
                super::super::PlannerDropTarget::Named(owner.symbol),
                owner.origin,
            )
        };
        let snapshot = MemberReturn {
            receiver: a.symbol,
            owners: [Some(a.clone()), Some(b.clone())],
        };
        let (ra, rb, rc) = (row(&a), row(&b), row(&c));
        let live = [a.clone(), b.clone()];
        assert_eq!(snapshot.owner(), Some(&a));
        assert!(snapshot.matches_error_rows(point, &live, &[rb, ra]));
        assert!(!snapshot.matches_error_rows(point, &live, &[ra, rb]));
        assert!(!snapshot.matches_error_rows(point, &live, &[rc, rb, ra]));
        assert!(!snapshot.matches_error_rows(point, &live, &[ra]));
        assert!(!snapshot.matches_error_rows(point, &live, &[rb, rb]));
        let rebound = OwnedValue {
            origin: c.origin,
            ..b
        };
        assert!(!snapshot.matches_error_rows(point, &[a, rebound.clone()], &[row(&rebound), ra]));
    }
}

pub(super) mod suffix_receipt;
