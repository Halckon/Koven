//! Take the real two-loan state only at the selected wrapper's own return.
use super::*;
use crate::ownership_checking::{UnitIterationCleanupAction as Action, UnitLoanFact};

impl DropPlanner<'_, '_> {
    pub(super) fn nested_return_loan_to_keep(
        &self,
        call: UnitExpressionId,
        state: &ValueState,
    ) -> Option<UnitLoanFact> {
        let [upstream, child] = self.checker.nested_borrow_returns.pair(call)?;
        let expected = if upstream.call() == call {
            upstream
        } else {
            child
        };
        let mut same = 0;
        let mut parent = 0;
        for pending in &state.pending_loans {
            if let model::PendingLoan(Action::EndCallLoan(loan), _, Some(_)) = pending {
                same += usize::from(loan == expected);
                parent += usize::from(loan == upstream);
            }
        }
        (same == 1 && parent == 1).then(|| expected.clone())
    }

    pub(super) fn seal_nested_return(
        &mut self,
        returned: UnitExpressionId,
        point: ExpressionId,
        state: &mut ValueState,
    ) {
        if self.checker.nested_borrow_returns.is_local(returned)
            || self.checker.unit_expression(point) != returned
            || !state.borrow_forward_transports.is_empty()
            || !state.borrow_call_transports.is_empty()
        {
            return;
        }
        let Some([expected_upstream, expected_child]) =
            self.checker.nested_borrow_returns.pair(returned)
        else {
            return;
        };
        if expected_child.call() != returned {
            return;
        }
        let [
            model::PendingLoan(Action::EndCallLoan(upstream), upstream_depth, Some(upstream_begin)),
            model::PendingLoan(Action::EndCallLoan(child), child_depth, Some(child_begin)),
        ] = state.pending_loans.as_slice()
        else {
            return;
        };
        if upstream != expected_upstream
            || child != expected_child
            || upstream_depth != child_depth
            || !upstream_begin.precedes(child_begin)
        {
            return;
        }
        // This is a transfer of the actual active chain, not two retirements at
        // CallReturn. The inherited root is neither newly acquired nor ended.
        state.pending_loans.clear();
        self.nested_return_seals
            .entry(returned)
            .and_modify(|state| *state = false)
            .or_insert(true);
    }
}

pub(super) struct LocalCustody {
    loans: [model::PendingLoan; 2],
    root: UnitSymbolId,
    owner: model::OwnedValue,
}

impl DropPlanner<'_, '_> {
    pub(super) fn record_selected_nested_local_birth(
        &mut self,
        root: UnitSymbolId,
        initializer: ExpressionId,
        state: &ValueState,
    ) {
        let Some(site) = self.checker.nested_borrow_returns.local_root(root) else {
            return;
        };
        if site.initializer != self.checker.unit_expression(initializer)
            || !self.loop_boundaries.is_empty()
        {
            return;
        }
        if let Some(factory) = site.factory
            && (!self.checker.entered_calls.contains(&site.initializer)
                || self.checker.call_dispatch.get(&site.initializer) != Some(&true)
                || self
                    .checker
                    .typed
                    .call(site.initializer)
                    .is_none_or(|call| {
                        call.target() != crate::type_checking::UnitCallTarget::Declaration(factory)
                    }))
        {
            return;
        }
        let Some(value) = state.position(root).map(|position| &state.values[position]) else {
            return;
        };
        // The checked source allows one birth, and the actual immutable slot
        // must remain the full same generation through its terminal take.
        if value.owner.is_some()
            || value.origin != value.declaration
            || self.checker.symbol_span(root).ok() != Some(value.declaration)
        {
            return;
        }
        self.nested_local_births
            .entry(root)
            .and_modify(|previous| *previous = None)
            .or_insert_with(|| Some(value.clone()));
    }

    pub(super) fn observe_selected_nested_local_take(
        &mut self,
        at: UnitExpressionId,
        value: &model::OwnedValue,
    ) {
        let Some(site) = self.checker.nested_borrow_returns.local_root(value.symbol) else {
            return;
        };
        let birth = self.nested_local_births.remove(&value.symbol).flatten();
        let ended = self.nested_local_ended.remove(&value.symbol);
        if at == site.take && birth.as_ref() == Some(value) && ended.as_ref() == Some(value) {
            self.nested_return_seals
                .entry(site.outer)
                .and_modify(|seal| *seal = false)
                .or_insert(true);
        } else {
            self.nested_return_seals.insert(site.outer, false);
        }
    }

    pub(super) fn take_selected_nested_local_binding(
        &mut self,
        binding: UnitSymbolId,
        initializer: ExpressionId,
        state: &mut ValueState,
    ) {
        let Some(site) = self.checker.nested_borrow_returns.local_binding(binding) else {
            return;
        };
        let Some(binding_fact) = self.borrow_binding_by_symbol(binding) else {
            return;
        };
        let outer = self.checker.unit_expression(initializer);
        if site.outer != outer || site.binding != binding {
            return;
        }
        let Some([expected_parent, expected_child]) =
            self.checker.nested_borrow_returns.pair(outer)
        else {
            return;
        };
        let crate::ownership_checking::UnitLoanTarget::Place(place) = binding_fact.origin() else {
            return;
        };
        let root = place.root();
        let [parent, child] = state.pending_loans.as_slice() else {
            return;
        };
        let Some((parent_token, child_token)) = parent.2.as_ref().zip(child.2.as_ref()) else {
            return;
        };
        let Some(owner) = self
            .nested_local_births
            .get(&root)
            .and_then(Option::as_ref)
            .filter(|birth| {
                state
                    .position(root)
                    .is_some_and(|position| &state.values[position] == *birth)
            })
            .cloned()
        else {
            return;
        };
        if expected_child.call() != outer
            || binding_fact.initializer() != outer
            || binding_fact.source_loan().is_none_or(|source| {
                (source.call(), source.argument())
                    != (expected_child.call(), expected_child.argument())
            })
            || self.nested_local_planner.contains_key(&binding)
            || !place.is_root()
            || expected_parent.target() != binding_fact.origin()
            || expected_child.target() != binding_fact.origin()
            || &parent.0 != &Action::EndCallLoan(expected_parent.clone())
            || &child.0 != &Action::EndCallLoan(expected_child.clone())
            || parent.1 != child.1
            || !parent_token.precedes(child_token)
        {
            return;
        }
        let Ok(loans) = <Vec<model::PendingLoan> as TryInto<[model::PendingLoan; 2]>>::try_into(
            std::mem::take(&mut state.pending_loans),
        ) else {
            unreachable!("checked exact pending loan cardinality")
        };
        self.nested_local_planner.insert(
            binding,
            LocalCustody {
                loans,
                root,
                owner: owner.clone(),
            },
        );
    }

    pub(super) fn end_selected_nested_local_binding(
        &mut self,
        binding: UnitSymbolId,
        point: PlannerDropPoint,
        state: &ValueState,
    ) {
        let Some(custody) = self.nested_local_planner.remove(&binding) else {
            return;
        };
        let unit_point = point.into_unit(self.checker.source_unit);
        if !matches!(
            unit_point,
            crate::ownership_checking::UnitDropPoint::AfterStatement(_)
        ) || !self
            .checker
            .borrow_results
            .ends
            .iter()
            .any(|fact| fact.binding() == binding && fact.point() == unit_point)
            || !state
                .position(custody.root)
                .is_some_and(|position| state.values[position] == custody.owner)
        {
            return;
        }
        let Some(site) = self.checker.nested_borrow_returns.local_binding(binding) else {
            return;
        };
        if unit_point != crate::ownership_checking::UnitDropPoint::AfterStatement(site.receipt_end)
            || self.nested_local_ended.contains_key(&custody.root)
        {
            return;
        }
        // Retire the exact real queue entries child before root. Ordinary
        // BorrowBindingEnd governs lexical emission, not a second raw End.
        let [parent, child] = custody.loans;
        let model::PendingLoan(Action::EndCallLoan(child), _, Some(child_begin)) = child else {
            return;
        };
        let model::PendingLoan(Action::EndCallLoan(parent), _, Some(parent_begin)) = parent else {
            return;
        };
        if child.argument() != parent.call() || !parent_begin.precedes(&child_begin) {
            return;
        }
        self.nested_local_ended.insert(custody.root, custody.owner);
    }
}
