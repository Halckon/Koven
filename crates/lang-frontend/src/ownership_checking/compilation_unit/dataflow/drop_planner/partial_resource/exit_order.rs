//! Authenticate a linear resource-cleanup schedule without assuming one carrier.
use super::{OwnedValue, PlannerDropFact, PlannerDropPoint, PlannerDropTarget, UnitSymbolId};
use crate::ast::ExpressionId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitLane {
    Ordinary(PlannerDropFact),
    Conditional(UnitSymbolId),
}

type Ranked<'a> = (usize, &'a OwnedValue);

/// Lexical rank is from the real incoming planner sequence, not branch order,
/// call order, or name order. Ordinary rows come from the actual return suffix.
pub(super) fn checked_exit_order<'a>(
    returned: ExpressionId,
    unaffected: &'a [OwnedValue],
    ranked: &'a [Ranked<'a>],
    actual: &'a [PlannerDropFact],
) -> Option<impl Iterator<Item = ExitLane> + 'a> {
    let len = unaffected.len().checked_add(ranked.len())?;
    let mut ordinary = unaffected.iter();
    let mut conditional = ranked.iter().peekable();
    let mut previous = None;
    for lexical_rank in 0..len {
        let owner = match conditional.peek() {
            Some((rank, _)) if *rank < lexical_rank => return None,
            Some((rank, _)) if *rank == lexical_rank => conditional.next()?.1,
            _ => ordinary.next()?,
        };
        if previous.is_some_and(|span: crate::source::Span| {
            span.source_id() != owner.declaration.source_id()
                || span.start() >= owner.declaration.start()
        }) {
            return None;
        }
        previous = Some(owner.declaration);
    }
    if ordinary.next().is_some() || conditional.next().is_some() {
        return None;
    }
    let expected = unaffected.iter().rev().map(|owner| {
        PlannerDropFact::new(
            PlannerDropPoint::ControlTransfer(returned),
            PlannerDropTarget::Named(owner.symbol),
            owner.origin,
        )
    });
    if !actual.iter().copied().eq(expected) {
        return None;
    }

    let mut conditional = ranked.iter().rev().peekable();
    let mut ordinary = actual.iter().copied();
    Some((0..len).rev().map(move |lexical_rank| {
        if conditional
            .peek()
            .is_some_and(|(rank, _)| *rank == lexical_rank)
        {
            ExitLane::Conditional(conditional.next().expect("checked carrier rank").1.symbol)
        } else {
            ExitLane::Ordinary(ordinary.next().expect("checked ordinary rank"))
        }
    }))
}
