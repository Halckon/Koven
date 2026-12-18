//! Retire only the actual indexed-call child loan in the isolated caller
//! replay. A shared formal retains its incoming loan and never gains a drop.
use super::{Checker, DropPlanner, IndexedCallerTrace, ValueState, model::PendingLoan};
use crate::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitIterationCleanupAction, UnitLoanFact, UnitLoanTarget,
    },
    parser::Expression,
    source::Span,
    type_checking::{ParameterMode, UnitExpressionId},
};

#[derive(Clone, Copy)]
pub(super) struct Site {
    binding: UnitSymbolId,
    root: UnitSymbolId,
    formal: Span,
    mode: ParameterMode,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    begin: Span,
}

impl Site {
    pub(super) fn checked(checker: &Checker<'_>, trace: &IndexedCallerTrace) -> Option<Self> {
        let UnitLoanTarget::Place(place) = &trace.origin else {
            return None;
        };
        let root = place.root();
        if !place.is_root()
            || root.source_unit() != trace.caller.source_unit()
            || checker.indexed_caller_declaration(trace.caller) != Some(trace.caller_declaration)
            || checker.symbol_kind(root) != Some(SymbolKind::ValueParameter)
        {
            return None;
        }
        let signature = checker
            .typed
            .signatures()
            .declaration(trace.caller_declaration)?
            .callable()?;
        let mut formals = signature
            .parameters()
            .iter()
            .filter(|p| p.symbol() == Some(root));
        let formal = formals.next()?;
        if formals.next().is_some()
            || checker.typed.expression_type(trace.source.argument()) != Some(formal.ty())
        {
            return None;
        }
        match formal.mode() {
            ParameterMode::Value if checker.is_move_only_variable(root) => {}
            ParameterMode::Borrow
                if checker
                    .bindings
                    .get(&root)
                    .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared) => {}
            _ => return None,
        }
        Some(Self {
            binding: trace.binding,
            root,
            formal: checker.symbol_span(root).ok()?,
            mode: formal.mode(),
            call: trace.source.call(),
            argument: trace.source.argument(),
            begin: trace.begin,
        })
    }

    pub(super) fn requires_owner_drop(self) -> bool {
        self.mode == ParameterMode::Value
    }

    pub(super) fn matches_owned_formal(self, symbol: UnitSymbolId) -> bool {
        self.mode == ParameterMode::Value && self.root == symbol
    }

    pub(super) fn is_shared_formal(self, symbol: UnitSymbolId) -> bool {
        self.mode == ParameterMode::Borrow && self.root == symbol
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn observes_indexed_formal(
        &self,
        binding: UnitSymbolId,
        loan: &UnitLoanFact,
        state: &ValueState,
    ) -> bool {
        let Some(site) = self.indexed_formal else {
            return false;
        };
        let UnitLoanTarget::Place(place) = loan.target() else {
            return false;
        };
        let valid_entry = match (site.mode, state.values.as_slice()) {
            (ParameterMode::Value, [owner]) => {
                owner.symbol == site.root
                    && owner.scope_depth == 0
                    && owner.origin == site.formal
                    && owner.declaration == site.formal
            }
            (ParameterMode::Borrow, []) => true,
            _ => false,
        };
        if !valid_entry {
            return false;
        }
        let mut pending = state
            .pending_loans
            .iter()
            .filter(|PendingLoan(action, _, _)| {
                matches!(action, UnitIterationCleanupAction::EndCallLoan(fact)
                if fact.call() == site.call && fact.argument() == site.argument)
            });
        if !matches!(pending.next(), Some(PendingLoan(
            UnitIterationCleanupAction::EndCallLoan(actual), 0, Some(_)
        )) if actual == loan)
            || pending.next().is_some()
        {
            return false;
        }
        binding == site.binding
            && loan.kind() == LoanKind::Shared
            && loan.call() == site.call
            && loan.argument() == site.argument
            && loan.begin_span() == site.begin
            && place.is_root()
            && place.root() == site.root
            && self.loop_boundaries.is_empty()
            && state.lambda.is_none()
            && state.borrow_bindings.is_empty()
            && state.pending_borrow_results.as_slice() == [binding]
            && self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(site.argument.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
            && self
                .checker
                .place(site.argument.expression())
                .is_ok_and(|actual| actual.as_ref() == Some(place))
    }
}
