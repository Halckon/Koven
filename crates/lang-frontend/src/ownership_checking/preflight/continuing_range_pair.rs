//! Sealed reader of exact two-root lexical cleanup from the owning Unit.
use super::*;
use crate::{source::Span, type_checking::UnitStatementId};

/// Certified two-root lexical cut and subsequent owning deliveries from one Unit.
/// The backend still authenticates the exact branch and all four observer calls.
#[derive(Clone, Copy, Debug)]
pub struct ContinuingRangePair {
    left: UnitSymbolId,
    right: UnitSymbolId,
    moves: [(UnitExpressionId, UnitExpressionId, Span); 2],
}

impl ContinuingRangePair {
    /// Check the exact descriptors and owning calls following the qualified scope.
    pub fn matches(
        self,
        lanes: [UnitSymbolId; 2],
        moves: [(UnitExpressionId, UnitExpressionId); 2],
        scope: Span,
    ) -> bool {
        [self.left, self.right] == lanes
            && self
                .moves
                .into_iter()
                .zip(moves)
                .all(|((call, arg, at), expected)| {
                    (call, arg) == expected
                        && at.source_id() == scope.source_id()
                        && at.start() > scope.end()
                })
            && self.moves[0].2.start() < self.moves[1].2.start()
    }
}

pub(super) fn certify(
    owned: &CompilationUnitOwnership,
) -> HashMap<UnitStatementId, ContinuingRangePair> {
    if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return HashMap::new();
    }
    let mut bindings = HashMap::new();
    let mut ends = HashMap::new();
    let mut scopes = HashMap::<_, Vec<_>>::new();
    let mut moves = HashMap::new();
    let mut drops = HashSet::new();
    for row in owned.borrow_results().bindings() {
        insert_unique(&mut bindings, row.binding(), row);
    }
    for row in owned.borrow_results().ends() {
        insert_unique(&mut ends, row.binding(), row.point());
        if let UnitDropPoint::AfterStatement(scope) = row.point() {
            scopes.entry(scope).or_default().push(row.binding());
        }
    }
    for row in owned.value_deliveries() {
        if row.kind() == UnitValueDeliveryKind::Move
            && let Some(place) = row.place()
        {
            insert_unique(&mut moves, place.root(), row);
        }
    }
    for row in owned.drops() {
        if let UnitDropTarget::Named(symbol) = row.target() {
            drops.insert(symbol);
        }
    }
    scopes
        .into_iter()
        .filter_map(|(scope, lanes)| {
            let [right, left] = lanes.as_slice() else {
                return None;
            };
            if right == left {
                return None;
            }
            let lane = |symbol: UnitSymbolId| {
                let unit = scope.source_unit();
                if symbol.source_unit() != unit
                    || ends.get(&symbol).copied().flatten()
                        != Some(UnitDropPoint::AfterStatement(scope))
                {
                    return None;
                }
                let binding = bindings.get(&symbol).copied().flatten()?;
                if binding.storage() != BorrowBindingStorage::NewRangeDescriptor
                    || binding.parent().is_some()
                    || binding.upstream_range_source().is_some()
                    || binding.source_loan().is_none()
                {
                    return None;
                }
                let UnitLoanTarget::Place(place) = binding.origin() else {
                    return None;
                };
                if !place.is_root()
                    || place.root().source_unit() != unit
                    || drops.contains(&place.root())
                {
                    return None;
                }
                let delivery = moves.get(&place.root()).copied().flatten()?;
                (delivery.call().source_unit() == unit
                    && delivery.argument().source_unit() == unit
                    && delivery.place().is_some_and(|place| place.is_root()))
                .then_some((
                    place.root(),
                    (delivery.call(), delivery.argument(), delivery.span()),
                ))
            };
            let (left_root, left_move) = lane(*left)?;
            let (right_root, right_move) = lane(*right)?;
            (left_root != right_root && left_move.0 != right_move.0 && left_move.1 != right_move.1)
                .then_some((
                    scope,
                    ContinuingRangePair {
                        left: *left,
                        right: *right,
                        moves: [left_move, right_move],
                    },
                ))
        })
        .collect()
}
