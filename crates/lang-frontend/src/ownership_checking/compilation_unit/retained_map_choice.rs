//! Sealed ordinary Unit receipt for the bounded, non-escaping retained Map
//! callback choice. A read-only frontend fact; no lowering or admission hook.
use super::{CompilationUnitOwnership, ValidatedCompilationUnitOwnership, dataflow};
use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{
        UnitDropFact, UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoanFact,
        UnitReceiverOwnershipFact,
    },
    source::Span,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// One exact source holder and its selected arm, in true/false order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedMapHolder {
    pub(super) declaration: UnitStatementId,
    pub(super) symbol: UnitSymbolId,
    pub(super) formation: UnitExpressionId,
    pub(super) capture_root: UnitSymbolId,
    pub(super) capture_span: Span,
    pub(super) arm_read: UnitExpressionId,
}
impl UnitRetainedMapHolder {
    /// Exact declaration, binding, formation, capture root and arm operand.
    pub fn identities(
        &self,
    ) -> (
        UnitStatementId,
        UnitSymbolId,
        UnitExpressionId,
        UnitSymbolId,
        Span,
        UnitExpressionId,
    ) {
        (
            self.declaration,
            self.symbol,
            self.formation,
            self.capture_root,
            self.capture_span,
            self.arm_read,
        )
    }
}

/// Original backing formal and final ordinary print, in authored tail order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedMapRoot {
    pub(super) symbol: UnitSymbolId,
    pub(super) statement: UnitStatementId,
    pub(super) call: UnitExpressionId,
    pub(super) read: UnitExpressionId,
}
impl UnitRetainedMapRoot {
    /// Original root, tail statement, actual print call and Name operand.
    pub fn identities(
        &self,
    ) -> (
        UnitSymbolId,
        UnitStatementId,
        UnitExpressionId,
        UnitExpressionId,
    ) {
        (self.symbol, self.statement, self.call, self.read)
    }
}

/// One original synchronous Map invocation and its actual normal retirement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedMapSite {
    pub(super) statement: UnitStatementId,
    pub(super) call: UnitExpressionId,
    pub(super) receiver: UnitExpressionId,
    pub(super) key: UnitExpressionId,
    pub(super) action: UnitExpressionId,
    pub(super) result: UnitSymbolId,
    pub(super) guard: (UnitStatementId, UnitExpressionId, bool),
    pub(super) print: UnitExpressionId,
    pub(super) receiver_loan: UnitLoanFact,
    pub(super) receiver_end: UnitReceiverOwnershipFact,
    pub(super) key_end: UnitLoanFact,
    pub(super) action_end: UnitLoanFact,
    pub(super) registered: [Action; 3],
    pub(super) removed: [Action; 3],
}
impl UnitRetainedMapSite {
    /// Original local declaration and call.
    pub fn call(&self) -> (UnitStatementId, UnitExpressionId) {
        (self.statement, self.call)
    }
    /// Actual source receiver/key/action operands.
    pub fn operands(&self) -> [UnitExpressionId; 3] {
        [self.receiver, self.key, self.action]
    }
    /// Result binding, exact guard polarity and guarded Print.
    pub fn continuation(
        &self,
    ) -> (
        UnitSymbolId,
        (UnitStatementId, UnitExpressionId, bool),
        UnitExpressionId,
    ) {
        (self.result, self.guard, self.print)
    }
    /// Checked source rows, not synthetic normal ends.
    pub fn checked_rows(
        &self,
    ) -> (
        &UnitLoanFact,
        &UnitReceiverOwnershipFact,
        &UnitLoanFact,
        &UnitLoanFact,
    ) {
        (
            &self.receiver_loan,
            &self.receiver_end,
            &self.key_end,
            &self.action_end,
        )
    }
    /// Actual registered and removed rows, in encounter order.
    pub fn retirement(&self) -> (&[Action; 3], &[Action; 3]) {
        (&self.registered, &self.removed)
    }
}

/// One independently sealed ordinary Unit receipt. The actual holder/roots
/// were authenticated by the planner; the selected binding has no joined
/// owner token. Does not choose a physical representation or route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRetainedMapChoiceReceipt {
    pub(super) scope: UnitStatementId,
    pub(super) caller: DeclarationId,
    pub(super) selector: (UnitExpressionId, UnitSymbolId),
    pub(super) split: (UnitStatementId, UnitExpressionId, UnitSymbolId),
    pub(super) receiver: UnitSymbolId,
    pub(super) prelude: [UnitStatementId; 2],
    pub(super) holders: [UnitRetainedMapHolder; 2],
    pub(super) roots: [UnitRetainedMapRoot; 2],
    pub(super) sites: [UnitRetainedMapSite; 3],
    pub(super) skipped: [UnitDropFact; 2],
    pub(super) selected_drop: UnitDropFact,
    pub(super) root_drops: [UnitDropFact; 2],
}
impl UnitRetainedMapChoiceReceipt {
    /// Exact original containing function and block.
    pub fn scope(&self) -> (DeclarationId, UnitStatementId) {
        (self.caller, self.scope)
    }
    /// Actual selector and selected binding; no synthetic owner identity.
    pub fn selection(
        &self,
    ) -> (
        (UnitExpressionId, UnitSymbolId),
        (UnitStatementId, UnitExpressionId, UnitSymbolId),
    ) {
        (self.selector, self.split)
    }
    /// Original borrowed Map formal.
    pub fn receiver(&self) -> UnitSymbolId {
        self.receiver
    }
    /// Authored block order, distinct from true/false holder order.
    pub fn ordered_statements(&self) -> impl Iterator<Item = UnitStatementId> + '_ {
        self.prelude
            .into_iter()
            .chain([self.split.0])
            .chain(
                self.sites
                    .iter()
                    .flat_map(|site| [site.statement, site.guard.0]),
            )
            .chain(self.roots.iter().map(|root| root.statement))
    }
    /// True/false holders and original backing roots.
    pub fn holders(&self) -> &[UnitRetainedMapHolder; 2] {
        &self.holders
    }
    /// Original backing formals and their final print sites, in authored tail order.
    pub fn roots(&self) -> &[UnitRetainedMapRoot; 2] {
        &self.roots
    }
    /// Three authored synchronous consumers.
    pub fn sites(&self) -> &[UnitRetainedMapSite; 3] {
        &self.sites
    }
    /// Actual opposite-holder, selected and backing-tail cleanup rows.
    pub fn drops(&self) -> (&[UnitDropFact; 2], UnitDropFact, &[UnitDropFact; 2]) {
        (&self.skipped, self.selected_drop, &self.root_drops)
    }
}

impl CompilationUnitOwnership {
    // Ordinary sealed publication only. Keep the storage private to the
    // defining module; sibling lowering providers receive read-only queries.
    pub(in crate::ownership_checking) fn ordinary_retained_map_choice(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.retained_map_choice
            .as_deref()
            .filter(|row| row.scope == scope)
    }

    pub(in crate::ownership_checking) fn ordinary_retained_map_choice_at(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.retained_map_choice
            .as_deref()
            .filter(|row| row.sites.iter().any(|site| site.call == call))
    }
}

impl ValidatedCompilationUnitOwnership {
    /// Bounded ordinary Unit evidence. No lookup on experimental providers.
    pub fn retained_map_choice(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.ownership().ordinary_retained_map_choice(scope)
    }
    /// Lookup of the same sealed receipt at an original Map call; no lowering authority.
    pub fn retained_map_choice_at(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.ownership().ordinary_retained_map_choice_at(call)
    }
}

// Before any prepared marker can be covered, require the original ordinary
// Unit boundary and recheck the exact final product rows. One optional receipt
// per Unit, including ambiguity/missing-proof markers from other sources.
pub(super) fn take_sealed(
    successful: bool,
    dataflow: &mut dataflow::Analysis,
) -> Option<Box<UnitRetainedMapChoiceReceipt>> {
    let choices = std::mem::take(&mut dataflow.retained_map_choices);
    if !successful
        || !dataflow.deferred.is_empty()
        || dataflow.when_observation.is_some()
        || dataflow.nullable_lexical_resource.is_some()
        || !dataflow.prepared_partial_resources.is_empty()
        || !dataflow.prepared_loop_resources.is_empty()
    {
        return None;
    }
    let [Some(receipt)] = choices.as_slice() else {
        return None;
    };
    let expected = [
        receipt.skipped[0],
        receipt.skipped[1],
        receipt.selected_drop,
        receipt.root_drops[0],
        receipt.root_drops[1],
    ];
    let mut actual = dataflow.drops.iter().filter(|row| {
        row.target() == UnitDropTarget::Named(receipt.receiver)
            || expected
                .iter()
                .any(|expected| row.target() == expected.target())
    });
    if expected.iter().any(|row| actual.next() != Some(row)) || actual.next().is_some() {
        return None;
    }
    // Only three calls: one bounded pass through each final loan table,
    // preserving multiplicity and checking the exact checked rows.
    let mut loans: [Vec<&UnitLoanFact>; 3] = std::array::from_fn(|_| Vec::new());
    let mut receivers: [Vec<&UnitReceiverOwnershipFact>; 3] = std::array::from_fn(|_| Vec::new());
    for row in &dataflow.loans {
        if let Some(i) = receipt
            .sites
            .iter()
            .position(|site| site.call == row.call())
        {
            loans[i].push(row);
        }
    }
    for row in &dataflow.receiver_facts {
        if let Some(i) = receipt
            .sites
            .iter()
            .position(|site| site.call == row.call())
        {
            receivers[i].push(row);
        }
    }
    for i in 0..3 {
        let site = &receipt.sites[i];
        let expected = [&site.receiver_loan, &site.key_end, &site.action_end];
        if receipt.sites[..i].iter().any(|old| old.call == site.call)
            || loans[i].len() != 3
            || expected.iter().zip(site.operands()).any(|(row, operand)| {
                row.call() != site.call
                    || row.argument() != operand
                    || loans[i].iter().filter(|actual| *actual == row).count() != 1
            })
            || receivers[i].as_slice() != [&site.receiver_end]
            || site.receiver_end.call() != site.call
            || site.registered
                != [
                    Action::EndReceiverLoan(site.receiver_end.clone()),
                    Action::EndCallLoan(site.key_end.clone()),
                    Action::EndCallLoan(site.action_end.clone()),
                ]
            || site.removed != site.registered
        {
            return None;
        }
    }
    choices.into_iter().next()?.map(Box::new)
}
