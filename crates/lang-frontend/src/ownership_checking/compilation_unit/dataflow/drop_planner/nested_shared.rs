//! Scoped ownership of a nested shared callable across replacement.
use super::*;
use crate::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget,
    },
    type_checking::UnitExpressionId,
};

pub(in crate::ownership_checking::compilation_unit) type Request =
    std::rc::Rc<std::cell::RefCell<Watch>>;

pub(in crate::ownership_checking::compilation_unit) struct Watch {
    physical: Option<receipt::PendingPhysical>,

    isolated_root: bool,

    marker_read: UnitExpressionId,

    held_residual_diagnostic: Option<crate::diagnostic::Diagnostic>,
    pub(super) owner: crate::name_resolution::DeclarationId,
    pub(super) item: crate::type_checking::UnitItemId,
    pub(super) reader_pending: Option<Result<ReaderEscrow, &'static str>>,
    pub(super) reader_result: Option<Result<ReaderEscrow, &'static str>>,
    pub(super) wrapper: UnitExpressionId,
    pub(super) child: UnitExpressionId,
    pub(super) initial: UnitExpressionId,
    pub(super) assignment: UnitExpressionId,
    pub(super) provider: UnitStatementId,
    pub(super) flags: UnitSymbolId,
    pub(super) root: UnitSymbolId,
    pub(super) marker: UnitSymbolId,
    pub(super) g: UnitSymbolId,
    pub(super) f: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) obstruction:
        Option<crate::source::Span>,
    pub(super) moved: Option<Result<(), &'static str>>,
    pub(super) committed: Option<Result<(), &'static str>>,
    pub(super) predecessor: Option<Result<Predecessor, &'static str>>,
    pub(super) tail: StatementId,
    pub(super) terminal: UnitExpressionId,
    pub(super) indirect_call: UnitExpressionId,
    pub(super) pending_indirect: Option<Result<IndirectHold, &'static str>>,
    pub(super) completed_indirect: Option<Result<IndirectHold, &'static str>>,
    pub(super) checked_marker: Option<UnitClosureCaptureDescriptor>,
    pub(super) checked_move: Option<UnitClosureCaptureDescriptor>,
    pub(super) checked_child: Option<UnitClosureCaptureDescriptor>,
    pub(super) observed_fields: Option<[UnitClosureCaptureDescriptor; 3]>,
    pub(super) selected_suffix: Option<Result<(), &'static str>>,
    pub(super) zero_exhaustion: Option<Result<(), &'static str>>,
}

/// Observed source identities only. The selected state has one static first
/// wrapper; no physical old/fresh pair or recurrence exists in this cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Predecessor {
    pub(super) zero: UnitExpressionId,
    pub(super) selected: UnitExpressionId,
    pub(super) planner_recognizes_transitive_retention: bool,
}

impl Watch {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn qualify_obstruction(
        &self,
        checker: &Checker<'_>,
        provider: StatementId,
        body_span: crate::source::Span,
        holder: UnitSymbolId,
        child: UnitExpressionId,
        root: UnitSymbolId,
        capture_span: crate::source::Span,
        entry: &super::super::State,
        next: &super::super::State,
        real_fallthrough: bool,
    ) -> Option<crate::source::Span> {
        let root_span = checker.symbol_span(root).ok()?;
        let initial = entry.closures.get(&holder)?;
        let installed = next.closures.get(&holder)?;
        let own_child = next.closure_captures.get(&self.wrapper)?;
        use super::super::{ActiveLoanOwner, ActiveLoanTarget};
        let live_child = next
            .loans
            .iter()
            .filter(|loan| {
                loan.owner == ActiveLoanOwner::Closure(child)
                    && loan.kind == LoanKind::Shared
                    && !loan.reserved
                    && matches!(&loan.target, ActiveLoanTarget::Place(place)
                    if place.is_root() && place.root() == root)
            })
            .count()
            == 1;
        (real_fallthrough
            && checker.active_same_backing_item == Some(self.item)
            && live_child
            && self.provider == UnitStatementId::new(checker.source_unit, provider)
            && self.assignment.source_unit() == checker.source_unit
            && root == self.root
            && holder == self.f
            && child == self.child
            && checker.symbol_kind(root)
                == Some(crate::name_resolution::SymbolKind::ValueParameter)
            && checker.bindings.get(&root).is_some_and(|row| {
                row.kind() == crate::ownership_checking::OwnershipBindingKind::Owned
            })
            && root_span.source_id() == body_span.source_id()
            && root_span.start() < body_span.start()
            && capture_span.source_id() == body_span.source_id()
            && capture_span.start() >= body_span.start()
            && capture_span.end() <= body_span.end()
            && !entry.moved.contains_key(&root)
            && !next.moved.contains_key(&root)
            && initial.len() == 1
            && initial.contains(&self.initial)
            && installed.len() == 1
            && installed.contains(&self.wrapper)
            && own_child.len() == 1
            && own_child.contains(&child))
        .then_some(capture_span)
    }
}

/// Deliberately private checked call subset, not a complete callable product.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ReaderEscrow {
    pub(super) owner: crate::name_resolution::DeclarationId,
    pub(super) typed_brand: std::sync::Arc<()>,
    pub(super) call: UnitExpressionId,
    pub(super) reader: crate::name_resolution::DeclarationId,
    pub(super) loan: crate::ownership_checking::UnitLoanFact,
    pub(super) begin: crate::ownership_checking::UnitLoanActionId,
    pub(super) end: crate::ownership_checking::UnitLoanActionId,
    pub(super) rows: [crate::ownership_checking::UnitLoanAction; 2],

    isolated_actions: Option<Vec<crate::ownership_checking::UnitLoanActionObservation>>,

    terminal_drop: Option<crate::ownership_checking::UnitDropFact>,
    pub(super) indirect: IndirectField,
    pub(super) marker: UnitClosureCaptureDescriptor,
    pub(super) child: UnitClosureCaptureDescriptor,
}

/// A real Checker pending closure hold, subsequently consumed only on its
/// ordinary normal return. Does not claim physical projection loan IDs.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct IndirectHold {
    pub(super) call: UnitExpressionId,
    pub(super) formation: UnitExpressionId,
    capture_origin: crate::source::Span,
    pub(super) explicit_callee_loan: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct IndirectField {
    pub(super) held: IndirectHold,
    pub(super) moved: UnitClosureCaptureDescriptor,
}

mod checked_calls;
pub(in crate::ownership_checking::compilation_unit::dataflow) use checked_calls::arm;
pub(in crate::ownership_checking::compilation_unit) use checked_calls::finish_unit;

mod candidate;
mod predecessors;
pub(in crate::ownership_checking::compilation_unit) use candidate::select_unit;

mod receipt;
pub use receipt::ScopedNestedCallableReceipt;
pub(in crate::ownership_checking::compilation_unit) use receipt::take_receipt;

mod isolated_root;
pub(in crate::ownership_checking::compilation_unit) use isolated_root::{
    take_residual_obstruction, veto_invalid_residual,
};
