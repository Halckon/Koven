//! Typed nested callable receipt with original Planner authority.
use super::*;

/// Checked seed, ordered wrapper fields, child capture and lexical reader loan.
pub type NestedCallableEvidence<'a> = (
    UnitExpressionId,
    [UnitClosureCaptureDescriptor; 2],
    UnitClosureCaptureDescriptor,
    UnitExpressionId,
    &'a crate::ownership_checking::UnitLoanFact,
    crate::name_resolution::DeclarationId,
);

/// Read-only named body receipt tied to the owning typed product.
#[derive(Debug, PartialEq, Eq)]
pub struct ScopedNestedCallableReceipt {
    item: crate::type_checking::UnitItemId,
    initial: UnitExpressionId,
    physical: NestedCallableLoop,
    isolated_root: bool,
    call: ReaderEscrow,
}

impl ScopedNestedCallableReceipt {
    pub(in crate::ownership_checking) fn item(&self) -> crate::type_checking::UnitItemId {
        self.item
    }

    /// Source owner/item, thin seed, ordered wrapper fields and concrete child capture, and actual reader.
    pub fn authenticated(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        owner: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<NestedCallableEvidence<'_>> {
        (std::sync::Arc::ptr_eq(&self.call.typed_brand, typed.analysis_owner())
            && self.call.owner == owner
            && self.item == item
            && self.call.indirect.held.explicit_callee_loan)
            .then_some((
                self.initial,
                [self.call.marker, self.call.indirect.moved],
                self.call.child,
                self.call.indirect.held.call,
                &self.call.loan,
                self.call.reader,
            ))
    }
}

pub(in crate::ownership_checking::compilation_unit) fn take_receipt(
    request: Request,
) -> Option<ScopedNestedCallableReceipt> {
    let mut watch = request.borrow_mut();
    let call = watch.reader_result.take()?.ok()?;
    Some(ScopedNestedCallableReceipt {
        item: watch.item,
        initial: watch.initial,
        isolated_root: watch.isolated_root,
        physical: watch.physical.take().and_then(|pending| {
            pending.finish(
                watch.assignment,
                watch.terminal,
                watch.root,
                watch.flags,
                watch.f,
            )
        })?,
        call,
    })
}

use crate::ownership_checking::{
    UnitDropFact, UnitIterationCleanupAction, UnitIterationOwnershipPlan,
};
type Row = (UnitDropPoint, UnitIterationCleanupAction);
pub(super) struct PendingPhysical {
    pub(super) marker_init: UnitExpressionId,
    pub(super) first: Option<UnitDropFact>,
    pub(super) element: Option<Row>,
    pub(super) zero: Option<[Row; 3]>,
    pub(super) selected: Option<[Row; 5]>,
    pub(super) zero_holder: Option<UnitDropFact>,
    pub(super) template: Option<UnitIterationOwnershipPlan>,
}

/// Qualified exact first/zero/source cleanup rows; no runtime cohort identities.
#[derive(Debug, PartialEq, Eq)]
pub struct NestedCallableLoop {
    template: UnitIterationOwnershipPlan,
    marker_init: UnitExpressionId,
    assignment: UnitExpressionId,
    terminal: UnitExpressionId,
    bindings: [UnitSymbolId; 3],
    first: UnitDropFact,
    element: Row,
    zero: [Row; 3],
    selected: [Row; 5],
    zero_holder: UnitDropFact,
}
impl PendingPhysical {
    fn finish(
        self,
        assignment: UnitExpressionId,
        terminal: UnitExpressionId,
        root: UnitSymbolId,
        flags: UnitSymbolId,
        holder: UnitSymbolId,
    ) -> Option<NestedCallableLoop> {
        Some(NestedCallableLoop {
            template: self.template?,
            marker_init: self.marker_init,
            assignment,
            terminal,
            bindings: [root, flags, holder],
            first: self.first?,
            element: self.element?,
            zero: self.zero?,
            selected: self.selected?,
            zero_holder: self.zero_holder?,
        })
    }
}
impl NestedCallableLoop {
    /// The exact provider template, formation, assignment and terminal.
    pub fn source(
        &self,
    ) -> (
        &UnitIterationOwnershipPlan,
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        [UnitSymbolId; 3],
    ) {
        (
            &self.template,
            self.marker_init,
            self.assignment,
            self.terminal,
            self.bindings,
        )
    }

    /// Exact observed first drop, element, zero exit and selected first suffix.
    pub fn actions(&self) -> (UnitDropFact, &Row, &[Row; 3], &[Row; 5], UnitDropFact) {
        (
            self.first,
            &self.element,
            &self.zero,
            &self.selected,
            self.zero_holder,
        )
    }
}
impl ScopedNestedCallableReceipt {
    /// Source and typed brand must match before accessing physical-route facts.
    pub fn physical(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        owner: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&NestedCallableLoop> {
        self.authenticated(typed, owner, item)?;
        self.isolated_root.then_some(())?;
        Some(&self.physical)
    }
}
