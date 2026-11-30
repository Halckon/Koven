//! Private, exact transfer/removal of three evaluated pending loan entries.
use super::super::inline_range_custody::nested_range_binding::bound;
use super::{DropPlanner, PlannerDropPoint, ValueState, action_source::ActionHandle, model};
use crate::ownership_checking::{BorrowSourceLoan, NestedRangeBinding};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        UnitDropPoint, UnitIterationCleanupAction as Action, UnitLoanFact, UnitValueDeliveryKind,
    },
    type_checking::UnitExpressionId,
};

#[derive(Clone, Debug)]
pub(super) struct Held {
    binding: UnitSymbolId,
    owner: model::OwnedValue,
    loans: Vec<model::PendingLoan>,
}

#[derive(Clone, Debug)]
pub(super) struct Ended {
    owner: model::OwnedValue,
    end: UnitDropPoint,
}

fn pending(loan: &model::PendingLoan) -> Option<(&UnitLoanFact, &ActionHandle, usize)> {
    let model::PendingLoan(Action::EndCallLoan(fact), depth, Some(handle)) = loan else {
        return None;
    };
    Some((fact, handle, *depth))
}

fn actual_pending(state: &ValueState, rows: &[UnitLoanFact; 3]) -> bool {
    let found = state
        .pending_loans
        .iter()
        .filter_map(pending)
        .filter(|(fact, _, _)| rows.contains(fact))
        .collect::<Vec<_>>();
    let [(a, ha, da), (b, hb, db), (c, hc, dc)] = found.as_slice() else {
        return false;
    };
    [*a, *b, *c] == [&rows[0], &rows[1], &rows[2]]
        && da == db
        && db == dc
        && ha.precedes(hb)
        && hb.precedes(hc)
}

pub(super) fn retain_carrier(
    planner: &DropPlanner<'_, '_>,
    call: UnitExpressionId,
    state: &ValueState,
) -> Option<UnitLoanFact> {
    let (site, rows) = bound(planner.checker)?;
    (site.caller == call && actual_pending(state, &rows)).then(|| rows[2].clone())
}

pub(super) fn bind(
    planner: &DropPlanner<'_, '_>,
    binding: UnitSymbolId,
    initializer: ExpressionId,
    state: &mut ValueState,
) {
    let Some((site, rows)) = bound(planner.checker) else {
        return;
    };
    if site.binding != binding
        || planner
            .checker
            .borrow_result_call(initializer)
            .map(|carrier| planner.checker.unit_expression(carrier))
            != Some(site.caller)
        || !actual_pending(state, &rows)
        || state.nested_range_held.is_some()
    {
        return;
    }
    let Some(owner) = state
        .position(site.owner)
        .map(|position| state.values[position].clone())
    else {
        return;
    };
    let loans = state
        .pending_loans
        .extract_if(.., |loan| {
            pending(loan).is_some_and(|(fact, _, _)| rows.contains(fact))
        })
        .collect::<Vec<_>>();
    state.nested_range_held = Some(Held {
        binding,
        owner,
        loans,
    });
}

pub(super) fn end(
    planner: &DropPlanner<'_, '_>,
    binding: UnitSymbolId,
    point: PlannerDropPoint,
    state: &mut ValueState,
    actual: &ActionHandle,
) {
    let Some((site, rows)) = bound(planner.checker) else {
        return;
    };
    let point = point.into_unit(planner.checker.source_unit);
    if site.binding != binding
        || point != UnitDropPoint::AfterStatement(site.end)
        || !planner
            .checker
            .borrow_results
            .ends
            .iter()
            .any(|end| end.binding() == binding && end.point() == point)
    {
        return;
    }
    if state
        .nested_range_held
        .as_ref()
        .is_none_or(|held| held.binding != binding)
    {
        return;
    }
    let Some(mut held) = state.nested_range_held.take() else {
        return;
    };
    if state
        .position(site.owner)
        .is_none_or(|position| state.values[position] != held.owner)
    {
        return;
    }
    // Pop real pending tokens child-to-root; the genuine lexical End emitter
    // uses this order later. Do not synthesize extra public raw EndCallLoan rows.
    for expected in rows.iter().rev() {
        let Some(token) = held.loans.pop() else {
            return;
        };
        let Some((fact, acquired, _)) = pending(&token) else {
            return;
        };
        if fact != expected || !acquired.precedes(actual) {
            return;
        }
    }
    if held.loans.is_empty() && state.nested_range_ended.is_none() {
        state.nested_range_ended = Some(Ended {
            owner: held.owner,
            end: point,
        });
    }
}

pub(super) fn moved(
    planner: &mut DropPlanner<'_, '_>,
    operand: UnitExpressionId,
    value: &model::OwnedValue,
    state: &mut ValueState,
) {
    let Some((site, rows)) = bound(planner.checker) else {
        return;
    };
    if value.symbol != site.owner || operand != site.terminal {
        return;
    }
    let Some(ended) = state.nested_range_ended.take() else {
        return;
    };
    if &ended.owner != value {
        return;
    }
    let mut moves = planner.checker.value_deliveries[planner.checker.source_delivery_base..]
        .iter()
        .filter(|move_| {
            move_.kind() == UnitValueDeliveryKind::Move
                && move_
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == site.owner)
        });
    let Some(delivery) = moves.next() else {
        return;
    };
    if moves.next().is_some() {
        return;
    }
    let call = delivery.call();
    if !matches!(planner.checker.parsed.ast().expressions().get(call.expression()).ok().map(|node| node.payload()),
        Some(crate::parser::Expression::Call { arguments, .. }) if matches!(arguments.as_slice(),
            [arg] if planner.checker.unit_expression(arg.value) == operand))
    {
        return;
    }
    let [first, second, carrier] = rows;
    let links = [carrier, second, first].map(|fact| BorrowSourceLoan {
        call: fact.call(),
        argument: fact.argument(),
    });
    let packet = NestedRangeBinding::new(site.binding, site.owner, links, ended.end, operand);
    planner.nested_range_seal = packet.map(|packet| (links[1].call(), site.binding, packet));
}
