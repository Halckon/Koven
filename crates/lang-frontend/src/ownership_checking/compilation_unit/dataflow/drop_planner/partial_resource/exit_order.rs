//! Authenticate a linear resource-cleanup schedule without assuming one carrier.
use super::{OwnedValue, PlannerDropFact, PlannerDropPoint, PlannerDropTarget, UnitSymbolId};
use crate::ast::ExpressionId;
use crate::ownership_checking::compilation_unit::prepared_partial_resource::LatePeerClose;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitLane {
    Ordinary(PlannerDropFact),
    Conditional(UnitSymbolId),
}

type Ranked<'a> = (usize, &'a OwnedValue);

// For either a return or a consuming call's Err successor, compare only
// ordinary survivors at that point. Their declaration order is supplied by
// the planner; current value origins need not be in declaration order.
pub(super) fn matches_ordinary_rows(
    point: PlannerDropPoint,
    survivors: &[OwnedValue],
    actual: impl Iterator<Item = PlannerDropFact>,
) -> bool {
    actual.eq(survivors.iter().rev().map(|owner| {
        PlannerDropFact::new(point, PlannerDropTarget::Named(owner.symbol), owner.origin)
    }))
}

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
    if !matches_ordinary_rows(
        PlannerDropPoint::ControlTransfer(returned),
        unaffected,
        actual.iter().copied(),
    ) {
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

fn late_peers_match(
    oldest: &OwnedValue,
    [middle, newest]: [&OwnedValue; 2],
    [close_newest, close_middle]: &[LatePeerClose; 2],
) -> bool {
    let owners = [oldest, middle, newest];
    owners.iter().enumerate().all(|(index, owner)| {
        owners[..index].iter().all(|older| {
            older.symbol != owner.symbol
                && older.origin != owner.origin
                && older.declaration.source_id() == owner.declaration.source_id()
                && older.declaration.start() < owner.declaration.start()
        })
    }) && close_newest.root == newest.symbol
        && close_newest.origin == newest.origin
        && close_middle.root == middle.symbol
        && close_middle.origin == middle.origin
        && close_newest.at != close_middle.at
}

// Both pre-branch acquisition exits are independent of the chosen close.
// The second acquisition can fail while only the oldest generation is live.
pub(super) fn acquisition_order(
    checker: &super::Checker<'_>,
    edge: &super::PartialResourceEdges,
    first: super::ResultRootSite,
    second: super::ResultRootSite,
    late_closes: Option<&[LatePeerClose; 2]>,
) -> Option<(
    super::UnitExpressionId,
    crate::ownership_checking::UnitDropFact,
)> {
    let peer = if let Some(closes) = late_closes {
        let [middle, newest] = edge.unaffected.as_slice() else {
            return None;
        };
        if edge.original_rank != 0
            || edge.additional.is_some()
            || edge.reinit.is_some()
            || middle.symbol != second.root
            || !late_peers_match(&edge.retained, [middle, newest], closes)
        {
            return None;
        }
        &edge.retained
    } else {
        match edge.unaffected.as_slice() {
            [first_owner]
                if edge.retained.symbol == second.root
                    && edge.original_rank == 1
                    && edge.additional.as_ref().is_some_and(|column| {
                        column.split.is_some() && column.rank == 2 && column.error_drop.is_some()
                    }) =>
            {
                first_owner
            }
            [first_owner] if edge.retained.symbol == second.root && edge.original_rank == 1 => {
                first_owner
            }
            [first_owner, second_owner]
                if second_owner.symbol == second.root
                    && edge.retained.symbol != second.root
                    && edge.original_rank == 2 =>
            {
                first_owner
            }
            _ => return None,
        }
    };
    if edge.absent_arm != 0 || peer.symbol != first.root {
        return None;
    }
    Some((
        first.acquisition,
        PlannerDropFact::new(
            PlannerDropPoint::ControlTransfer(second.acquisition.expression()),
            PlannerDropTarget::Named(peer.symbol),
            peer.origin,
        )
        .into_unit(checker.source_unit),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn late_close_rows_must_match_both_actual_peers_in_reverse_order() {
        let fixture = Fixture::new(&[(
            "main.ko",
            r#"fun run(): Unit { val a = "A"; val b = "B"; val c = "C"; println(b) }"#,
        )]);
        let make = |name, literal| {
            let expression = fixture.expression(0, literal);
            let span = fixture.parsed[0]
                .ast()
                .expressions()
                .get(expression)
                .unwrap()
                .span();
            OwnedValue {
                indexed_generation: None,
                owner: None,
                symbol: fixture.local(0, name),
                origin: span,
                declaration: span,
                scope_depth: 1,
            }
        };
        let [a, b, c] = [
            make("a", r#""A""#),
            make("b", r#""B""#),
            make("c", r#""C""#),
        ];
        let event = |literal, owner: &OwnedValue| {
            let at = super::super::UnitExpressionId::new(
                owner.symbol.source_unit(),
                fixture.expression(0, literal),
            );
            LatePeerClose {
                at,
                root: owner.symbol,
                origin: owner.origin,
                call: at,
                argument: at,
                error: None,
            }
        };
        let [last, middle] = [event(r#""C""#, &c), event(r#""B""#, &b)];
        assert!(late_peers_match(&a, [&b, &c], &[last, middle]));
        assert!(!late_peers_match(&a, [&b, &c], &[middle, last]));
        assert!(!late_peers_match(&a, [&b, &c], &[last, last]));
        assert!(!late_peers_match(&a, [&c, &b], &[last, middle]));
        let stale = LatePeerClose {
            origin: a.origin,
            ..last
        };
        assert!(!late_peers_match(&a, [&b, &c], &[stale, middle]));
    }
}
