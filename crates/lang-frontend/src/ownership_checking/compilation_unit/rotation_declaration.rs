//! Named declaration and body receipts. None can validate a generic Unit.
use super::dataflow::rotation_candidate;
use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{UnitClosureCaptureDescriptor, UnitDropFact, UnitIterationOwnershipPlan},
    type_checking::{
        CompilationUnitTypes, UnitCallDescriptor, UnitExpressionId, UnitItemId, UnitStatementId,
        UnitTypeId,
    },
};
use std::sync::Arc;

/// Scope-specific declaration readiness. This cannot produce generic
/// ownership facts or authorize runtime cleanup.
pub struct UnitRotationDeclaration {
    name: DeclarationId,
    owner: Arc<()>,
    ready: rotation_candidate::Ready,
}

/// Source IDs and typed declarations for one exact rotating wrapper.
pub struct UnitRotationDeclarationView<'a> {
    ready: &'a rotation_candidate::Ready,
}

/// One source-qualified Builder transaction. Runtime slot identity and
/// per-role custody still have to be established by the dedicated consumer.
pub struct UnitRotationBody(rotation_candidate::Ready);

impl UnitRotationDeclaration {
    pub(super) fn from_published(
        ready: &rotation_candidate::Ready,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
        item: UnitItemId,
    ) -> Option<Self> {
        if !ready.published {
            return None;
        }
        let ready = ready.named(declaration, item)?;
        Some(Self {
            name: declaration,
            owner: typed.analysis_owner().clone(),
            ready: ready.clone(),
        })
    }

    /// Bind to the exact planned declaration and same typed analysis.
    pub fn for_source(
        &self,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
        item: UnitItemId,
    ) -> Option<UnitRotationDeclarationView<'_>> {
        if declaration != self.name || !Arc::ptr_eq(typed.analysis_owner(), &self.owner) {
            return None;
        }
        self.ready
            .named(declaration, item)
            .map(|ready| UnitRotationDeclarationView { ready })
    }
}

impl UnitRotationDeclaration {
    /// Consume the checked declaration ticket once, only for the exact owner
    /// and first provider. No generic query provider is returned.
    pub fn into_body(
        self,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
        item: UnitItemId,
        first_provider: UnitStatementId,
    ) -> Option<UnitRotationBody> {
        self.for_source(typed, declaration, item)?;
        if self.ready.site.providers[0] != first_provider {
            return None;
        }
        Some(UnitRotationBody(self.ready))
    }
}

impl UnitRotationBody {
    /// Exact enclosing scope, backing initializer and both typed assignment expressions.
    pub fn scope(&self) -> (UnitStatementId, UnitExpressionId, [UnitExpressionId; 2]) {
        let site = self.0.site;
        (site.scope, site.backing_constructor, site.assignments)
    }

    /// Current, prior and backing in the carried-field order.
    pub fn bindings(&self) -> [UnitSymbolId; 3] {
        self.0.site.bindings
    }

    /// Both complete actual Planner providers. The first exhaustion includes
    /// a zero-only backing drop; do not emit it on a selected cohort.
    pub fn providers(&self) -> [&UnitIterationOwnershipPlan; 2] {
        self.0.planner.providers.each_ref()
    }

    /// First actual lexical retirement, not a steady-generation authorization.
    pub fn initial_retirement(&self) -> UnitDropFact {
        self.0.planner.mirror[0].1
    }

    /// Backing retirement on first-provider zero exhaustion only.
    pub fn zero_backing(&self) -> UnitDropFact {
        self.0.planner.mirror[1].1
    }

    /// The matched same-pass reader acquisition and its sole CallReturn end.
    pub fn reader_loan(&self) -> &crate::ownership_checking::UnitLoanFact {
        &self.0.declaration.reader_loan
    }

    /// Exact wrapper formation and its two lexical move fields.
    pub fn wrapper(&self) -> (UnitExpressionId, &[UnitClosureCaptureDescriptor; 2]) {
        (self.0.site.outer, &self.0.site.outer_fields)
    }

    /// Exact original call and holder, with both captured retirement rows in
    /// reverse order before the wrapper. A physical wrapper drop covers them.
    pub fn terminal(&self) -> (UnitExpressionId, UnitSymbolId, [UnitDropFact; 3]) {
        let rows = self.0.planner.mirror;
        (
            self.0.site.terminal,
            self.0.site.outer_holder,
            [rows[2].1, rows[3].1, rows[4].1],
        )
    }
}

impl UnitRotationDeclarationView<'_> {
    /// Ordered current and prior slots, then the single shared backing root.
    pub fn bindings(&self) -> [UnitSymbolId; 3] {
        self.ready.site.bindings
    }

    /// Initial first/second thin lambdas, fresh shared child, then outer wrapper.
    pub fn callables(&self) -> [(UnitExpressionId, UnitStatementId, UnitTypeId); 4] {
        self.ready
            .declaration
            .callables
            .map(|row| (row.descriptor.expression(), row.body, row.ty))
    }

    /// Checked shared backing field; not a runtime loan.
    pub fn shared_capture(&self) -> UnitClosureCaptureDescriptor {
        self.ready.site.capture
    }

    /// Ordered ownership moves into wrapper fields.
    pub fn wrapper_fields(&self) -> &[UnitClosureCaptureDescriptor; 2] {
        &self.ready.site.outer_fields
    }

    /// Checked direct Borrow call made by the fresh shared child.
    pub fn reader(&self) -> &UnitCallDescriptor {
        &self.ready.declaration.shared_read
    }
}
