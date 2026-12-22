//! Authentication seam for one unconditional fallible peer move after a split.
//! A proved join carrier is not part of the flat planner's before/after values.
use super::*;
use crate::ownership_checking::compilation_unit::prepared_partial_resource::LatePeerClose;
use std::collections::BTreeSet;

pub(super) struct PeerExit {
    pub(super) at: UnitExpressionId,
    pub(super) moved: NormalResourceMove,
    pub(super) generation: OwnedValue,
    pub(super) ordinary_error: Vec<PlannerDropFact>,
    pub(super) carrier: OwnedValue,
}

pub(super) fn same_generation(left: &OwnedValue, right: &OwnedValue) -> bool {
    left == right
        && match (&left.indexed_generation, &right.indexed_generation) {
            (None, None) => true,
            (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
            _ => false,
        }
}

/// Authenticate, but do not authorize lowering. Invoke from an explicitly
/// indexed outer suffix statement, never opportunistically from nested
/// propagation. `frontier` is the retained ordinary ledger at the join for
/// the first step, and the previous step's successful ledger thereafter.
pub(super) fn checked_peer_exit(
    checker: &Checker<'_>,
    receivers: &OnceCell<AdmissionIndex>,
    at: UnitExpressionId,
    (carrier, frontier): (&OwnedValue, &[OwnedValue]),
    (before, success, actual_error): (&ValueState, &ValueState, &[PlannerDropFact]),
    return_carrier: crate::type_checking::UnitTypeId,
) -> Option<PeerExit> {
    let propagation = checker.typed.result_propagation(at)?;
    let call = propagation.operand();
    let desc = checker.typed.call(call)?;
    let source = checker.source_unit;
    if !matches!(frontier.len(), 1 | 2)
        || !settled(before)
        || !settled(success)
        || at.source_unit() != source
        || propagation.return_carrier() != return_carrier
        || propagation.operand_carrier() != return_carrier
        || Some(propagation.success_type()) != checker.typed.types().builtin(BuiltinType::Unit)
        || !desc.arguments().is_empty()
        || checker.typed.expression_falls_through(at) != Some(true)
        || before.values.len() != frontier.len()
        || !before
            .values
            .iter()
            .zip(frontier)
            .all(|(a, b)| same_generation(a, b))
    {
        return None;
    }
    // Cleanup rank is not derived from the consumed symbol: the preserved column
    // was declared *before* all peers, so a later error must drop it last.
    let mut owners = BTreeSet::new();
    let mut slots = Vec::new();
    let mut previous = None;
    for owner in std::iter::once(carrier).chain(frontier) {
        if owner.symbol.source_unit() != source
            || !owners.insert(owner.symbol)
            || owner
                .owner
                .as_ref()
                .is_some_and(|slot| slots.contains(&slot))
            || owner.declaration.source_id() != carrier.declaration.source_id()
            || previous.is_some_and(|position| owner.declaration.start() <= position)
        {
            return None;
        }
        previous = Some(owner.declaration.start());
        slots.extend(owner.owner.as_ref());
    }
    let receiver = desc.receiver()?;
    let crate::type_checking::UnitCallReceiverOrigin::Expression(argument) = receiver.origin()
    else {
        return None;
    };
    let place = checker.place(argument.expression()).ok()??;
    if !place.is_root() {
        return None;
    }
    let root = place.root();
    let generation = frontier.iter().find(|owner| owner.symbol == root)?;
    let moved = observe_normal_resource_receiver_move(checker, receivers, call, root, Some(at))?;
    let survivors = frontier.iter().filter(|owner| owner.symbol != root);
    if success.values.len() + 1 != frontier.len()
        || !survivors
            .clone()
            .zip(&success.values)
            .all(|(a, b)| same_generation(a, b))
        || !actual_error
            .iter()
            .copied()
            .eq(survivors.rev().map(|owner| {
                PlannerDropFact::new(
                    PlannerDropPoint::ControlTransfer(at.expression()),
                    PlannerDropTarget::Named(owner.symbol),
                    owner.origin,
                )
            }))
    {
        return None;
    }
    Some(PeerExit {
        at,
        moved,
        generation: generation.clone(),
        ordinary_error: actual_error.to_vec(),
        carrier: carrier.clone(),
    })
}

/// Choose only the bounded three-acquisition, implicit-else form followed by
/// exactly two direct propagations. Other suffixes cannot create observations.
pub(super) fn source_suffix<'a>(
    checker: &Checker<'_>,
    statements: &'a [StatementId],
) -> Option<(&'a [StatementId], StatementId, [UnitExpressionId; 2])> {
    let [locals @ .., split, close_a, close_b] = statements else {
        return None;
    };
    if locals.len() != 4 {
        return None;
    }
    let ast = checker.parsed.ast();
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    if !matches!(
        ast.expressions().get(expression(*split)?).ok()?.payload(),
        Expression::If {
            else_branch: None,
            ..
        }
    ) {
        return None;
    }
    let actual = |statement| {
        let id = checker.unit_expression(expression(statement)?);
        let row = checker.typed.result_propagation(id)?;
        let call = checker.typed.call(row.operand())?;
        (call.arguments().is_empty()
            && call
                .receiver()
                .is_some_and(|receiver| receiver.mode() == ParameterMode::Value))
        .then_some(id)
    };
    Some((locals, *split, [actual(*close_a)?, actual(*close_b)?]))
}

impl Preparation {
    pub(in super::super) fn is_late_peer(&self, id: UnitExpressionId) -> bool {
        self.pending
            .as_ref()
            .and_then(|candidate| candidate.site.result?.late_peers)
            .is_some_and(|sites| sites.contains(&id))
    }

    pub(in super::super) fn observe_late_peer(
        &mut self,
        checker: &Checker<'_>,
        receivers: &OnceCell<AdmissionIndex>,
        id: UnitExpressionId,
        (before, success, rows): (&ValueState, &ValueState, &[PlannerDropFact]),
    ) {
        if self
            .try_late_peer(checker, receivers, id, (before, success, rows))
            .is_none()
        {
            self.pending = None;
            self.late_peer_rows = [None, None];
        }
    }

    fn try_late_peer(
        &mut self,
        checker: &Checker<'_>,
        receivers: &OnceCell<AdmissionIndex>,
        id: UnitExpressionId,
        states: (&ValueState, &ValueState, &[PlannerDropFact]),
    ) -> Option<()> {
        let candidate = self.pending.as_ref()?;
        let site = candidate.site.result?;
        let sites = site.late_peers?;
        let [first, last] = &self.late_peer_rows;
        if last.is_some()
            || candidate.edge.original_rank != 0
            || candidate.edge.additional.is_some()
            || candidate.edge.reinit.is_some()
        {
            return None;
        }
        let [peer, newest] = candidate.edge.unaffected.as_slice() else {
            return None;
        };
        let (index, untouched, moving): (_, &[_], _) = match first {
            None => (0, &candidate.edge.unaffected, newest),
            Some(previous) if same_generation(&previous.generation, newest) => {
                (1, std::slice::from_ref(peer), peer)
            }
            _ => return None,
        };
        if sites[index] != id {
            return None;
        }
        let result = checked_peer_exit(
            checker,
            receivers,
            id,
            (&candidate.edge.retained, untouched),
            states,
            site.derived?.return_carrier,
        )?;
        if !same_generation(&result.generation, moving) {
            return None;
        }
        self.late_peer_rows[index] = Some(result);
        Some(())
    }

    pub(super) fn check_late_peer_return(
        &mut self,
        checker: &Checker<'_>,
        returned: UnitExpressionId,
        state: &ValueState,
        facts: &[PlannerDropFact],
        candidate: &ReturnCandidate,
    ) -> Option<()> {
        let [Some(first), Some(second)] = &self.late_peer_rows else {
            return None;
        };
        if returned != candidate.site.returned
            || !checker.diagnostics.is_empty()
            || !settled(state)
            || !state.values.is_empty()
            || candidate.site.result?.late_peers? != [first.at, second.at]
            || first.moved.call == second.moved.call
            || !same_generation(&first.carrier, &second.carrier)
        {
            return None;
        }
        let ordinary = |point| {
            facts
                .get(candidate.frontier..)
                .into_iter()
                .flatten()
                .copied()
                .filter(move |row| row.point() == PlannerDropPoint::ControlTransfer(point))
        };
        (ordinary(first.at.expression()).eq(first.ordinary_error.iter().copied())
            && ordinary(second.at.expression()).eq(second.ordinary_error.iter().copied())
            && facts
                .get(candidate.frontier..)?
                .iter()
                .all(|row| match row.point() {
                    PlannerDropPoint::ControlTransfer(id) => {
                        [first.at.expression(), second.at.expression()].contains(&id)
                    }
                    _ => continuation::ordinary_tail_facts(std::slice::from_ref(row)),
                }))
        .then_some(())
    }
    pub(super) fn seal_late_peers(&mut self, checker: &Checker<'_>) -> Option<[LatePeerClose; 2]> {
        let [Some(c), Some(b)] = std::mem::take(&mut self.late_peer_rows) else {
            return None;
        };
        let [peer] = c.ordinary_error.as_slice() else {
            return None;
        };
        if !b.ordinary_error.is_empty() {
            return None;
        }
        let row = |event: PeerExit, error| LatePeerClose {
            at: event.at,
            root: event.generation.symbol,
            origin: event.generation.origin,
            call: event.moved.call,
            argument: event.moved.argument,
            error,
        };
        let peer = peer.into_unit(checker.source_unit);
        Some([row(c, Some(peer)), row(b, None)])
    }
}
