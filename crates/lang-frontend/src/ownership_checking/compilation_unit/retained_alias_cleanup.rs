//! Sealed retained-root callback continuation. No branch or call root cleanup authority.
use super::dataflow::drop_planner::conditional_alias_cleanup::RetainedReceipt;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitDropPoint, UnitDropTarget, UnitLoanFact},
    type_checking::{UnitExpressionId, UnitStatementId},
};
use std::collections::BTreeMap;

/// First normal synchronous consumer of the same selected holder, with no owner cleanup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedAliasFirstCall {
    call: UnitExpressionId,
    statement: UnitStatementId,
    view_end: UnitLoanFact,
    scalar_loan: UnitLoanFact,
    callback_slot: usize,
    following_print: UnitStatementId,
}
impl UnitRetainedAliasFirstCall {
    /// Original first call, with source identity.
    pub const fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Its authored statement.
    pub const fn statement(&self) -> UnitStatementId {
        self.statement
    }
    /// Exact first callback loan whose actual normal return was observed.
    pub const fn view_end(&self) -> &UnitLoanFact {
        &self.view_end
    }
    /// Exact first scalar loan (incoming Shared formal).
    pub const fn scalar_loan(&self) -> &UnitLoanFact {
        &self.scalar_loan
    }
    /// Positional callback parameter.
    pub const fn callback_slot(&self) -> usize {
        self.callback_slot
    }
    /// Original normally completing print between the two calls.
    pub const fn following_print(&self) -> UnitStatementId {
        self.following_print
    }
}

/// Sealed proof of a selected callback's normal continuation with two retained roots.
/// Authenticates only the original holder cleanups and later ordinary root drops;
/// it never authorizes backing-root destruction at the branch or callback return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedConditionalAliasCleanup {
    scope: UnitStatementId,
    prelude: [UnitStatementId; 4],
    split_statement: UnitStatementId,
    between: [UnitStatementId; 1],
    call_statement: UnitStatementId,
    suffix: [UnitStatementId; 1],
    split: UnitExpressionId,
    call: UnitExpressionId,
    chosen: UnitSymbolId,
    arms: [(UnitExpressionId, UnitSymbolId); 2],
    preformed: [(UnitStatementId, UnitSymbolId); 2],
    view_end: UnitLoanFact,
    scalar_end: UnitLoanFact,
    callback_slot: usize,
    skipped_holders: [UnitDropFact; 2],
    flat_chosen: UnitDropFact,
    root_drops: [UnitDropFact; 2],
    first_call: Option<UnitRetainedAliasFirstCall>,
}
impl UnitRetainedConditionalAliasCleanup {
    /// Actual ordinary structured block.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Source execution order including retained root statements.
    pub fn ordered_statements(&self) -> impl Iterator<Item = UnitStatementId> {
        self.prelude
            .into_iter()
            .chain([self.split_statement])
            .chain(self.between)
            .chain(
                self.first_call
                    .iter()
                    .flat_map(|first| [first.statement, first.following_print]),
            )
            .chain([self.call_statement])
            .chain(self.suffix)
    }
    /// Optional first call converges with the same retained holder, without terminal cleanup.
    pub fn first_call(&self) -> Option<&UnitRetainedAliasFirstCall> {
        self.first_call.as_ref()
    }
    /// Original local roots then holders (in authored order).
    pub fn prelude(&self) -> &[UnitStatementId] {
        &self.prelude
    }
    /// Control statement preceding the call.
    pub const fn split_statement(&self) -> UnitStatementId {
        self.split_statement
    }
    /// Standalone original invocation.
    pub const fn call_statement(&self) -> UnitStatementId {
        self.call_statement
    }
    /// Exact intervening read-only statement.
    pub fn between(&self) -> &[UnitStatementId] {
        &self.between
    }
    /// Ordinary suffix with backing root reads.
    pub fn suffix(&self) -> &[UnitStatementId] {
        &self.suffix
    }
    /// Selecting expression and real call.
    pub const fn points(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.split, self.call)
    }
    /// The immutable selected binding, with no alias move.
    pub const fn bindings(&self) -> (UnitSymbolId, UnitSymbolId) {
        (self.chosen, self.chosen)
    }
    /// Actual closure holder declarations.
    pub const fn preformed(&self) -> [(UnitStatementId, UnitSymbolId); 2] {
        self.preformed
    }
    /// Exact incoming shared capture formations and roots.
    pub const fn arms(&self) -> [(UnitExpressionId, UnitSymbolId); 2] {
        self.arms
    }
    /// Real callback view retirement on normal return.
    pub const fn view_end(&self) -> &UnitLoanFact {
        &self.view_end
    }
    /// Actual scalar operand's shared loan, separately authenticated.
    pub const fn scalar_loan(&self) -> &UnitLoanFact {
        &self.scalar_end
    }
    /// Actual branch-entry destruction of the unchosen holder only.
    pub const fn skipped_holders(&self) -> &[UnitDropFact; 2] {
        &self.skipped_holders
    }
    /// Original ordinary selected holder cleanup at call return.
    pub const fn flat_chosen(&self) -> UnitDropFact {
        self.flat_chosen
    }
    /// Original backing root rows at later ordinary suffix read sites, not branch/call cleanup.
    pub const fn root_drops(&self) -> &[UnitDropFact; 2] {
        &self.root_drops
    }
    /// Exact direct call mapping, not a general ABI.
    pub const fn callback_slot(&self) -> usize {
        self.callback_slot
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::ownership_checking) struct RetainedAliases {
    by_scope: BTreeMap<UnitStatementId, UnitRetainedConditionalAliasCleanup>,
    by_call: BTreeMap<UnitExpressionId, UnitStatementId>,
}
impl RetainedAliases {
    #[cfg(test)]
    pub(in crate::ownership_checking) fn is_empty(&self) -> bool {
        self.by_scope.is_empty()
    }

    pub(in crate::ownership_checking::compilation_unit) fn build(
        enabled: bool,
        receipts: Vec<RetainedReceipt>,
        drops: &[UnitDropFact],
    ) -> Self {
        if !enabled || receipts.is_empty() {
            return Self::default();
        }
        let relevant: std::collections::BTreeSet<_> = receipts
            .iter()
            .flat_map(|r| {
                r.witness.site.arms.iter().map(|arm| arm.source).chain(
                    r.skipped_holders
                        .iter()
                        .chain(std::iter::once(&r.flat_chosen))
                        .filter_map(|row| match row.target() {
                            UnitDropTarget::Named(symbol) => Some(symbol),
                            _ => None,
                        }),
                )
            })
            .collect();
        let mut rows: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for row in drops {
            if let UnitDropTarget::Named(symbol) = row.target()
                && relevant.contains(&symbol)
            {
                rows.entry(symbol).or_default().push(*row);
            }
        }
        let mut out = Self::default();
        for receipt in receipts {
            let candidate = (|| {
                // Raw planner deltas do not by themselves authorize publication:
                // subsequent filtering may prune, duplicate or contradict a row.
                let unique_original = |expected: UnitDropFact| {
                    let UnitDropTarget::Named(symbol) = expected.target() else {
                        return false;
                    };
                    let Some(candidates) = rows.get(&symbol) else {
                        return false;
                    };
                    let mut at_point = candidates
                        .iter()
                        .filter(|row| row.point() == expected.point());
                    at_point.next() == Some(&expected) && at_point.next().is_none()
                };
                if !receipt
                    .skipped_holders
                    .into_iter()
                    .chain([receipt.flat_chosen])
                    .all(unique_original)
                {
                    return None;
                }
                let site = receipt.witness.site;
                let view_operand = site.view_operand();
                let retained = site.retained?;
                if retained.callback_slot > 1
                    || receipt.view_end.call() != site.call
                    || receipt.scalar_end.call() != site.call
                    || Some(receipt.view_end.argument()) != view_operand
                    || receipt.scalar_end.argument() != retained.scalar.0
                    || receipt.scalar_end.argument() == receipt.view_end.argument()
                {
                    return None;
                }
                let unit = site.split.source_unit();
                let stmt = |id| UnitStatementId::new(unit, id);
                let arms = site.arms.map(|arm| (arm.formation, arm.source));
                let root_row = |index: usize| {
                    let [row] = rows.get(&arms[index].1)?.as_slice() else {
                        return None;
                    };
                    (row.point() == UnitDropPoint::AfterExpression(retained.reads[index])
                        && row.value_origin() == receipt.origins[index])
                        .then_some(*row)
                };
                let first_call = match (retained.first, receipt.first) {
                    (None, None) if retained.scalar.1.is_some() => None,
                    (Some(first), Some(ends)) if retained.scalar.1.is_none() => {
                        use crate::ownership_checking::{LoanKind, UnitLoanTarget};
                        if first.call == site.call
                            || first.callback_slot != 1
                            || retained.callback_slot != 1
                            || ends.view.call() != first.call
                            || ends.scalar.call() != first.call
                            || ends.view.argument() != first.callback
                            || ends.scalar.argument() != first.scalar.0
                            || ends.view.kind() != LoanKind::Shared
                            || ends.scalar.kind() != LoanKind::Shared
                            || !matches!(ends.view.target(),UnitLoanTarget::Place(place) if place.is_root()&&place.root()==site.chosen)
                            || !matches!(ends.scalar.target(),UnitLoanTarget::Place(place) if place.is_root()&&place.root()==first.scalar.1)
                            || receipt.view_end.kind() != LoanKind::Shared
                            || receipt.scalar_end.kind() != LoanKind::Shared
                            || !matches!(receipt.view_end.target(),UnitLoanTarget::Place(place) if place.is_root()&&place.root()==site.chosen)
                            || !matches!(receipt.scalar_end.target(),UnitLoanTarget::Temporary(argument) if *argument==retained.scalar.0)
                            || rows
                                .get(&site.chosen)
                                .is_none_or(|rs| rs.as_slice() != [receipt.flat_chosen])
                        {
                            return None;
                        }
                        Some(UnitRetainedAliasFirstCall {
                            call: first.call,
                            statement: stmt(first.statement),
                            view_end: ends.view,
                            scalar_loan: ends.scalar,
                            callback_slot: first.callback_slot,
                            following_print: stmt(first.following_print.0),
                        })
                    }
                    _ => return None,
                };
                Some(UnitRetainedConditionalAliasCleanup {
                    scope: stmt(site.scope),
                    prelude: retained.prelude.map(stmt),
                    split_statement: stmt(site.statements[0]),
                    between: [stmt(site.prefix?.0)],
                    call_statement: stmt(site.statements[1]),
                    suffix: [stmt(retained.suffix)],
                    split: site.split,
                    call: site.call,
                    chosen: site.chosen,
                    arms,
                    preformed: site.preformed?.map(|(id, symbol)| (stmt(id), symbol)),
                    view_end: receipt.view_end,
                    scalar_end: receipt.scalar_end,
                    callback_slot: retained.callback_slot,
                    skipped_holders: receipt.skipped_holders,
                    flat_chosen: receipt.flat_chosen,
                    root_drops: [root_row(0)?, root_row(1)?],
                    first_call,
                })
            })();
            if let Some(proof) = candidate {
                if out.by_scope.contains_key(&proof.scope) || out.by_call.contains_key(&proof.call)
                {
                    return Self::default();
                }
                if let Some(first) = proof.first_call() {
                    if out.by_call.insert(first.call(), proof.scope).is_some() {
                        return Self::default();
                    }
                }
                out.by_call.insert(proof.call, proof.scope);
                out.by_scope.insert(proof.scope, proof);
            }
        }
        out
    }
    pub(in crate::ownership_checking) fn scope(
        &self,
        id: UnitStatementId,
    ) -> Option<&UnitRetainedConditionalAliasCleanup> {
        self.by_scope.get(&id)
    }
    pub(in crate::ownership_checking) fn call(
        &self,
        id: UnitExpressionId,
    ) -> Option<&UnitRetainedConditionalAliasCleanup> {
        self.by_scope.get(self.by_call.get(&id)?)
    }
}

/// Preserve the existing terminal publication independently from retained receipts.
pub(super) fn publish_aliases(
    enabled: bool,
    terminal: Vec<super::dataflow::drop_planner::conditional_alias_cleanup::Receipt>,
    retained: Vec<RetainedReceipt>,
    drops: &[UnitDropFact],
) -> (
    BTreeMap<UnitExpressionId, UnitStatementId>,
    BTreeMap<UnitStatementId, super::UnitConditionalAliasCleanup>,
    RetainedAliases,
) {
    let mut conditional_alias_views = BTreeMap::new();
    let conditional_alias_cleanups = if enabled {
        terminal
            .into_iter()
            .map(|receipt| {
                let cleanup = super::UnitConditionalAliasCleanup::new(receipt);
                if let Some(view) = cleanup.view_end() {
                    conditional_alias_views.insert(view.call(), cleanup.scope());
                }
                (cleanup.scope(), cleanup)
            })
            .collect()
    } else {
        Default::default()
    };
    (
        conditional_alias_views,
        conditional_alias_cleanups,
        RetainedAliases::build(enabled, retained, drops),
    )
}
