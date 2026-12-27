//! Explicitly requested mixed-loop preparation; never an admitted whole Unit.
use std::{cell::RefCell, sync::Arc};

use crate::{
    name_resolution::{
        DeclarationId, SourceUnitInput, UnitSymbolId, ValidatedCompilationUnitNames,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{
        CompilationUnitTypes, TypeEnvironment, UnitExpressionId, UnitFinalTypeReceipt, UnitItemId,
        UnitStatementId, UnitTypeId, ValidatedCompilationUnitTypes,
    },
};

use super::{
    CompilationUnitOwnership, OwnershipCheckingError, UnitConditionalAliasCleanup, UnitDropFact,
    UnitOwnershipDeferredFact, compilation_unit::check_with_mixed_loop_capture,
};

use super::{UnitDirectCallLoanEndFact, UnitDropPoint, UnitDropTarget, UnitLoanFact};
mod private_list_iteration;
mod scoped_facts;
pub(super) use private_list_iteration::CheckedPrivateListIteration;
pub use scoped_facts::MixedLoopFacts;

/// Exact physical continuation of the authored mixed-loop arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedLoopTransfer {
    /// Next iteration of the identified while.
    Continue,
    /// Exit from the identified while.
    Break,
    /// Bare Unit return in the identified caller.
    Return,
}

/// Read-only FE evidence for the retained callback; carries no execution authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixedLoopRetainedCallback {
    /// The actual call and its inline environment formation.
    pub call: UnitExpressionId,
    /// The actual closure formation, also the Borrow argument's temporary.
    pub formation: UnitExpressionId,
    /// The statically resolved direct consumer declaration.
    pub consumer: DeclarationId,
    /// The current fresh owner root, not another identically typed binding.
    pub root: UnitSymbolId,
    /// The original formation of that owner in the watched loop frame.
    pub birth: UnitExpressionId,
    /// The lexical frame checked before and after the call.
    pub frame: usize,
    /// The actual Shared loan of the closure environment, retired at this call.
    pub loan: UnitLoanFact,
    /// The original CallReturn drop, after that loan and the captured loan end.
    pub environment_drop: UnitDropFact,
}

/// Original typed binding identity of one live same-round spectator.
#[derive(Clone, Copy, Debug)]
pub struct MixedLoopPeerBirth {
    symbol: UnitSymbolId,
    formation: UnitExpressionId,
    declaration: Span,
}

impl MixedLoopPeerBirth {
    pub(super) fn new(
        symbol: UnitSymbolId,
        formation: UnitExpressionId,
        declaration: Span,
    ) -> Self {
        Self {
            symbol,
            formation,
            declaration,
        }
    }

    /// Binding identity in the original source unit.
    pub fn symbol(&self) -> UnitSymbolId {
        self.symbol
    }
    /// Exact typed resource-construction expression.
    pub fn formation(&self) -> UnitExpressionId {
        self.formation
    }
    /// Span of the local binding name, also the planner retirement origin.
    pub fn declaration(&self) -> Span {
        self.declaration
    }
}

/// The two same-round spectators in declaration order and their original cleanup
/// rows per edge in reverse declaration order. The carrier is separately proved.
#[derive(Debug)]
pub struct MixedLoopSameRoundPeers {
    frame: usize,
    births: [MixedLoopPeerBirth; 2],
    rows: [[UnitDropFact; 2]; 2],
}

impl MixedLoopSameRoundPeers {
    pub(super) fn new(
        frame: usize,
        births: [MixedLoopPeerBirth; 2],
        rows: [[UnitDropFact; 2]; 2],
    ) -> Self {
        Self {
            frame,
            births,
            rows,
        }
    }

    /// The frontend lexical loop-frame depth, not an SSA block identifier.
    pub fn frame(&self) -> usize {
        self.frame
    }
    /// Older then younger, in source declaration order.
    pub fn births(&self) -> &[MixedLoopPeerBirth; 2] {
        &self.births
    }
    /// Younger then older on the natural backedge.
    pub fn natural_drops(&self) -> &[UnitDropFact; 2] {
        &self.rows[0]
    }
    /// Younger then older on the identified authored continue edge.
    pub fn continue_drops(&self) -> &[UnitDropFact; 2] {
        &self.rows[1]
    }
}

/// A single ordinary Shared argument loan of the already-existing outer owner.
/// Constructed only from the actual pending loan and checked CallReturn cut;
/// never a closure/environment receipt or independent lowering authority.
#[derive(Clone, Debug)]
pub struct MixedLoopOuterBorrow {
    call: UnitExpressionId,
    argument: UnitExpressionId,
    callee: DeclarationId,
    loan: UnitLoanFact,
    completed_end: Option<UnitDirectCallLoanEndFact>,
}

impl MixedLoopOuterBorrow {
    pub(super) fn new(
        call: UnitExpressionId,
        argument: UnitExpressionId,
        callee: DeclarationId,
        loan: UnitLoanFact,
    ) -> Self {
        Self {
            call,
            argument,
            callee,
            loan,
            completed_end: None,
        }
    }
    /// Exact common-tail call.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Its actual source argument.
    pub fn argument(&self) -> UnitExpressionId {
        self.argument
    }
    /// Its selected ordinary declaration.
    pub fn callee(&self) -> DeclarationId {
        self.callee
    }
    /// The actual shared root-place loan, ended at this call's normal return.
    pub fn loan(&self) -> &UnitLoanFact {
        &self.loan
    }

    /// The actual completed planner row in this scoped transaction, not
    /// an ordinary Unit publication. Only a sealed plan exposes this receipt.
    pub fn completed_end(&self) -> Option<&UnitDirectCallLoanEndFact> {
        self.completed_end.as_ref()
    }

    fn matches_end(&self, end: &UnitDirectCallLoanEndFact) -> bool {
        end.loan() == &self.loan
            && end.point() == UnitDropPoint::CallReturn(self.call)
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
    }

    fn seal_completed_end(&mut self, rows: &[UnitDirectCallLoanEndFact]) -> Option<()> {
        let point = UnitDropPoint::CallReturn(self.call);
        let mut ends = rows
            .iter()
            .filter(|end| end.loan().call() == self.call || end.point() == point);
        let end = ends.next()?;
        if self.completed_end.is_some() || !self.matches_end(end) || ends.next().is_some() {
            return None;
        }
        self.completed_end = Some(end.clone());
        Some(())
    }
}

/// The preheader owner has one immutable source identity. This pending value is
/// private: only the complete original planner row stream can seal retirement.
#[derive(Debug)]
pub(super) struct MixedLoopOuterPending {
    symbol: UnitSymbolId,
    formation: UnitExpressionId,
    declaration: Span,
    resource: UnitTypeId,
    function_body: UnitStatementId,
    frame: usize,
    break_exit: Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)>,
    return_drop: Option<UnitDropFact>,
    common_borrow: Option<MixedLoopOuterBorrow>,
}

impl MixedLoopOuterPending {
    pub(super) fn new(
        symbol: UnitSymbolId,
        formation: UnitExpressionId,
        declaration: Span,
        resource: UnitTypeId,
        function_body: UnitStatementId,
        frame: usize,
        common_borrow: Option<MixedLoopOuterBorrow>,
    ) -> Self {
        Self {
            symbol,
            formation,
            declaration,
            resource,
            function_body,
            frame,
            break_exit: None,
            return_drop: None,
            common_borrow,
        }
    }

    // Only the actual checked Return callback can supply this ordinary row.
    pub(super) fn bind_return_drop(&mut self, row: UnitDropFact) -> Option<()> {
        if self.return_drop.is_some()
            || self.break_exit.is_some()
            || self.common_borrow.is_some()
            || !matches!(row.point(), UnitDropPoint::ControlTransfer(jump) if jump.source_unit() == self.symbol.source_unit())
            || row.target() != UnitDropTarget::Named(self.symbol)
            || row.value_origin() != self.declaration
            || row.is_conditional_temporary()
        {
            return None;
        }
        self.return_drop = Some(row);
        Some(())
    }

    pub(super) fn seal(&self, drops: &[UnitDropFact]) -> Option<MixedLoopInvariantOuter> {
        let mut rows = drops
            .iter()
            .copied()
            .filter(|row| row.target() == UnitDropTarget::Named(self.symbol));
        if let Some(return_drop) = self.return_drop
            && rows.next()? != return_drop
        {
            return None;
        }
        let post_drop = rows.next()?;
        if rows.next().is_some()
            || post_drop.point() != UnitDropPoint::AfterStatement(self.function_body)
            || post_drop.value_origin() != self.declaration
            || self.symbol.source_unit() != self.formation.source_unit()
            || self.symbol.source_unit() != self.function_body.source_unit()
            || self.common_borrow.as_ref().is_some_and(|borrow| {
                self.break_exit.is_some()
                    || borrow.call.source_unit() != self.symbol.source_unit()
                    || borrow.argument.source_unit() != self.symbol.source_unit()
                    || borrow.loan.call() != borrow.call
                    || borrow.loan.argument() != borrow.argument
                    || borrow.loan.kind() != super::LoanKind::Shared
                    || !borrow
                        .completed_end()
                        .is_some_and(|end| borrow.matches_end(end))
                    || drops
                        .iter()
                        .any(|row| row.point() == UnitDropPoint::CallReturn(borrow.call))
                    || !matches!(borrow.loan.target(), super::UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == self.symbol)
            })
        {
            return None;
        }
        Some(MixedLoopInvariantOuter {
            symbol: self.symbol,
            formation: self.formation,
            declaration: self.declaration,
            resource: self.resource,
            function_body: self.function_body,
            frame: self.frame,
            post_drop,
            break_exit: self.break_exit,
            return_drop: self.return_drop,
            common_borrow: self.common_borrow.clone(),
        })
    }
}

/// Read-only invariant owner, separate from same-round peers. It survives the
/// actual natural and explicit loop edges and retires at the original enclosing lexical point.
#[derive(Debug)]
pub struct MixedLoopInvariantOuter {
    symbol: UnitSymbolId,
    formation: UnitExpressionId,
    declaration: Span,
    resource: UnitTypeId,
    function_body: UnitStatementId,
    frame: usize,
    post_drop: UnitDropFact,
    break_exit: Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)>,
    return_drop: Option<UnitDropFact>,
    common_borrow: Option<MixedLoopOuterBorrow>,
}

impl MixedLoopInvariantOuter {
    /// Source-qualified immutable binding identity.
    pub fn symbol(&self) -> UnitSymbolId {
        self.symbol
    }
    /// Real typed resource construction before the loop.
    pub fn formation(&self) -> UnitExpressionId {
        self.formation
    }
    /// Binding marker and original retirement origin.
    pub fn declaration(&self) -> Span {
        self.declaration
    }
    /// The checked resource construction type.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// Original enclosing function block.
    pub fn function_body(&self) -> UnitStatementId {
        self.function_body
    }
    /// Outer lexical frame (the fresh carrier's frame is one deeper).
    pub fn frame(&self) -> usize {
        self.frame
    }
    /// The actual checked Break target, header condition, and authored jump;
    /// None for the original Continue route. Never a synthesized exit phi.
    pub fn break_exit(&self) -> Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)> {
        self.break_exit
    }
    /// The unique authenticated common-tail ordinary shared read, if present.
    pub fn common_borrow(&self) -> Option<&MixedLoopOuterBorrow> {
        self.common_borrow.as_ref()
    }
    /// The actual normal lexical row, not a synthesized cleanup obligation.
    pub fn post_drop(&self) -> UnitDropFact {
        self.post_drop
    }
    /// The separately observed, mutually exclusive bare Return retirement.
    pub fn return_drop(&self) -> Option<UnitDropFact> {
        self.return_drop
    }
}

/// Read-only projection of one observed pair; does not authorize execution.
#[derive(Debug)]
pub struct MixedLoopPlan {
    /// Containing source-qualified callable.
    pub caller: UnitItemId,
    /// Exact enclosing loop, its condition and body.
    pub loop_scope: (UnitStatementId, UnitExpressionId, UnitStatementId),
    /// Exact merge control and retained arm of the conditional owner.
    pub split: (UnitExpressionId, usize),
    /// Source binding, original formation, origin and resource type.
    pub generation: (UnitSymbolId, UnitExpressionId, Span, UnitTypeId),
    /// Source call, argument and resolved declaration that consumes ownership.
    pub move_call: (UnitExpressionId, UnitExpressionId, DeclarationId),
    /// Authored exit guard, runtime condition, selected arm and jump.
    pub guard: (
        UnitExpressionId,
        UnitExpressionId,
        UnitStatementId,
        UnitExpressionId,
    ),
    /// Physical explicit transfer kind, not inferred from the target block.
    pub transfer: MixedLoopTransfer,
    /// Natural and explicit cleanup points, in that order.
    pub points: [UnitDropPoint; 2],
    /// Existing ordinary actions of both points, preserving planner order.
    pub actions: [Vec<UnitDropFact>; 2],
    /// Exact peer birth and the same transaction's separately qualified peer drops.
    /// Present only for the sealed retained-callback continue pair.
    pub ordered_peer: Option<(UnitSymbolId, UnitExpressionId, [UnitDropFact; 2])>,
    pub(super) same_round_peers: Option<MixedLoopSameRoundPeers>,
    pub(super) outer_pending: Vec<MixedLoopOuterPending>,
    pub(super) invariant_outer: Vec<MixedLoopInvariantOuter>,
    /// Synchronous retained-edge observation, available only on a sealed pair.
    pub retained_callback: Option<MixedLoopRetainedCallback>,
}

impl MixedLoopPlan {
    /// Only valid when consuming the plan from the same authenticated ownership transaction.
    pub fn same_round_peers(&self) -> Option<&MixedLoopSameRoundPeers> {
        self.same_round_peers.as_ref()
    }

    /// The separately sealed preheader owner, if this plan has one.
    pub fn invariant_outer(&self) -> Option<&MixedLoopInvariantOuter> {
        match self.invariant_outer.as_slice() {
            [outer] => Some(outer),
            _ => None,
        }
    }

    /// Exact source declaration order of the sealed loop-invariant owners.
    /// Two entries are admitted only for the narrow ordinary Continue, bare Break or bare Return pair.
    pub fn invariant_outers(&self) -> &[MixedLoopInvariantOuter] {
        &self.invariant_outer
    }

    /// Called only on the private staged plan after the actual ordinary exit
    /// has been checked before and after cleanup by the original outer probe.
    pub(super) fn confirm_outer_break_exit(
        &mut self,
        statement: UnitStatementId,
        condition: UnitExpressionId,
    ) -> Option<()> {
        if !matches!(self.outer_pending.as_slice(), [_] | [_, _])
            || self.transfer != MixedLoopTransfer::Break
            || (statement, condition) != (self.loop_scope.0, self.loop_scope.1)
            || self.outer_pending.iter().any(|pending| {
                pending.break_exit.is_some()
                    || pending.return_drop.is_some()
                    || pending.common_borrow.is_some()
            })
        {
            return None;
        }
        // The staged probe observed both original roots unchanged at the
        // same real loop exit before and after ordinary cleanup.
        for pending in &mut self.outer_pending {
            pending.break_exit = Some((statement, condition, self.guard.3));
        }
        Some(())
    }

    fn seal_outer(&mut self, drops: &[UnitDropFact]) -> Option<()> {
        let pending = std::mem::take(&mut self.outer_pending);
        if !pending.is_empty() {
            if !self.invariant_outer.is_empty()
                || pending.len() > 2
                || self.same_round_peers.is_some()
                || self.ordered_peer.is_some()
                || self.retained_callback.is_some()
                || !match self.transfer {
                    MixedLoopTransfer::Return => {
                        pending.len() == 2
                            && self.actions[0].is_empty()
                            && pending
                                .iter()
                                .rev()
                                .map(|outer| outer.return_drop)
                                .eq(self.actions[1].iter().copied().map(Some))
                    }
                    _ => self.actions.iter().all(Vec::is_empty),
                }
                || pending.iter().any(|outer| {
                    outer.symbol == self.generation.0
                        || outer.formation == self.generation.1
                        || outer.resource != self.generation.3
                        || !match self.transfer {
                            MixedLoopTransfer::Continue => {
                                outer.break_exit.is_none() && outer.return_drop.is_none()
                            }
                            MixedLoopTransfer::Break => {
                                outer.return_drop.is_none()
                                    && outer.break_exit
                                        == Some((
                                            self.loop_scope.0,
                                            self.loop_scope.1,
                                            self.guard.3,
                                        ))
                            }
                            MixedLoopTransfer::Return => {
                                outer.break_exit.is_none()
                                    && outer.common_borrow.is_none()
                                    && outer.return_drop.is_some_and(|row| {
                                        row.point() == UnitDropPoint::ControlTransfer(self.guard.3)
                                    })
                            }
                        }
                })
            {
                return None;
            }
            if let [older, younger] = pending.as_slice()
                && (!matches!(
                    self.transfer,
                    MixedLoopTransfer::Continue
                        | MixedLoopTransfer::Break
                        | MixedLoopTransfer::Return
                ) || older.symbol == younger.symbol
                    || older.formation == younger.formation
                    || older.declaration.source_id() != younger.declaration.source_id()
                    || older.declaration.start() >= younger.declaration.start()
                    || older.frame != younger.frame
                    || older.function_body != younger.function_body
                    || (older.common_borrow.is_some()
                        && self.transfer != MixedLoopTransfer::Continue)
                    || younger.common_borrow.is_some())
            {
                return None;
            }
            let sealed = pending
                .iter()
                .map(|outer| outer.seal(drops))
                .collect::<Option<Vec<_>>>()?;
            if let [older, younger] = sealed.as_slice() {
                let older_index = drops.iter().position(|row| *row == older.post_drop)?;
                let younger_index = drops.iter().position(|row| *row == younger.post_drop)?;
                if younger_index >= older_index {
                    return None;
                }
                if self.transfer == MixedLoopTransfer::Return {
                    let older_return = drops
                        .iter()
                        .position(|row| Some(*row) == older.return_drop)?;
                    let younger_return = drops
                        .iter()
                        .position(|row| Some(*row) == younger.return_drop)?;
                    if younger_return >= older_return || older_return >= younger_index {
                        return None;
                    }
                }
            }
            self.invariant_outer = sealed;
        }
        Some(())
    }
}

/// Opaque actual planner observation bound to the exact typed analysis.
#[derive(Debug)]
pub struct MixedLoopCleanupProof {
    typed: Arc<()>,
    ownership: Option<Arc<()>>,
    marker: UnitOwnershipDeferredFact,
    plan: MixedLoopPlan,
    ordinary: Option<Vec<UnitDropFact>>,
    alias: Option<Box<UnitConditionalAliasCleanup>>,
    independent_alias: Option<Box<UnitConditionalAliasCleanup>>,
    private_list_iteration: Option<Box<CheckedPrivateListIteration>>,
}

impl MixedLoopCleanupProof {
    /// Pair this forwarded plan with the exact sealed planner transaction,
    /// not a second ownership pass over an otherwise identical typed Unit.
    pub fn matches_ownership(&self, owned: &CompilationUnitOwnership) -> bool {
        self.ownership.as_ref().is_some_and(|owner| {
            Arc::ptr_eq(owner, owned.mixed_loop_analysis_owner())
                && owned.diagnostics().is_empty()
                && owned.deferred() == [self.marker]
        })
    }

    /// Expose the selected plan only when all three stage products belong to
    /// this scoped preparation; this does not authorize an arbitrary entry root.
    pub fn validated_plan(
        &self,
        typed: &ValidatedCompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        owned: &CompilationUnitOwnership,
    ) -> Option<&MixedLoopPlan> {
        // Old consumers have not authenticated the outer binding/edges.
        if !self.plan.invariant_outer.is_empty() {
            return None;
        }
        self.validated_plan_with_invariant_outer(typed, final_types, owned)
    }

    /// Explicit intake for a consumer that also verifies the outer invariant's
    /// actual lowering. The default intake does not admit these plans.
    pub fn validated_plan_with_invariant_outer(
        &self,
        typed: &ValidatedCompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        owned: &CompilationUnitOwnership,
    ) -> Option<&MixedLoopPlan> {
        if !self.plan.outer_pending.is_empty()
            || (self.plan.retained_callback.is_some() && self.ordinary.is_none())
            || self.plan.invariant_outers().iter().any(|outer| {
                !owned
                    .drops()
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(outer.symbol()))
                    .eq(outer
                        .return_drop
                        .iter()
                        .chain(std::iter::once(&outer.post_drop)))
            })
        {
            return None;
        }
        if let [older, younger] = self.plan.invariant_outers() {
            if self.plan.transfer == MixedLoopTransfer::Return {
                let older_row = older.return_drop?;
                let younger_row = younger.return_drop?;
                if self.plan.actions[1] != [younger_row, older_row]
                    || owned.drops().iter().position(|row| *row == younger_row)?
                        >= owned.drops().iter().position(|row| *row == older_row)?
                {
                    return None;
                }
            }
            let older = owned
                .drops()
                .iter()
                .position(|row| *row == older.post_drop)?;
            let younger = owned
                .drops()
                .iter()
                .position(|row| *row == younger.post_drop)?;
            if younger >= older {
                return None;
            }
        }
        (owned.is_compatible_with(typed)
            && self.matches_ownership(owned)
            && Arc::ptr_eq(&self.typed, typed.types().analysis_owner())
            && final_types.is_same_analysis(typed.types()))
        .then_some(&self.plan)
    }

    /// Expose only the exact caller, owner and authored transfer in the same analysis.
    pub fn for_site(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        caller: UnitItemId,
        root: UnitSymbolId,
        jump: UnitExpressionId,
    ) -> Option<&MixedLoopPlan> {
        if !self.plan.invariant_outer.is_empty() {
            return None;
        }
        self.for_site_with_invariant_outer(typed, final_types, caller, root, jump)
    }

    /// Exact site lookup for the explicit outer-invariant-aware consumer.
    pub fn for_site_with_invariant_outer(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        caller: UnitItemId,
        root: UnitSymbolId,
        jump: UnitExpressionId,
    ) -> Option<&MixedLoopPlan> {
        if !self.plan.outer_pending.is_empty()
            || (self.plan.retained_callback.is_some() && self.ordinary.is_none())
            || ((self.plan.same_round_peers.is_some() || !self.plan.invariant_outer.is_empty())
                && self.ownership.is_none())
        {
            return None;
        }
        (Arc::ptr_eq(&self.typed, typed.analysis_owner())
            && final_types.is_same_analysis(typed)
            && self.plan.caller == caller
            && self.plan.generation.0 == root
            && self.plan.guard.3 == jump)
            .then_some(&self.plan)
    }
}

/// The output of one explicitly opted-in ownership transaction. Nested or
/// unrelated checks have no observer unless the caller passes this sink.
#[derive(Default)]
pub(super) struct Capture(
    RefCell<Vec<MixedLoopCleanupProof>>,
    RefCell<Vec<CheckedPrivateListIteration>>,
    Vec<SourceId>,
);

impl Capture {
    pub(super) fn permits_private_list_source(&self, source: SourceId) -> bool {
        self.2.contains(&source)
    }

    pub(super) fn observe_private_list_iteration(&self, receipt: CheckedPrivateListIteration) {
        self.1.borrow_mut().push(receipt);
    }

    /// Observe one *ordinary* completed sibling before the Unit-wide refusal
    /// clears the public tables. This never publishes through ordinary APIs.
    pub(super) fn record_independent_alias(
        &self,
        typed: &CompilationUnitTypes,
        deferred: &[UnitOwnershipDeferredFact],
        alias: impl FnOnce() -> UnitConditionalAliasCleanup,
    ) {
        if let [row] = self.0.borrow_mut().as_mut_slice()
            && deferred == [row.marker]
            && Arc::ptr_eq(&row.typed, typed.analysis_owner())
            && row.plan.retained_callback.is_some()
            && row.alias.is_none()
            && row.independent_alias.is_none()
            && row.ordinary.is_some()
        {
            let alias = alias();
            if alias.scope().source_unit() != row.marker.expression().source_unit()
                && alias.preformed().is_some()
                && alias.skipped_holders().is_some()
                && alias.alias_statement().is_none()
                && alias.prefix().is_none()
                && alias.view_end().is_some()
            {
                row.independent_alias = Some(Box::new(alias));
            }
        }
    }

    pub(super) fn observe(
        &self,
        typed: &CompilationUnitTypes,
        marker: UnitOwnershipDeferredFact,
        plan: MixedLoopPlan,
    ) {
        self.0.borrow_mut().push(MixedLoopCleanupProof {
            typed: Arc::clone(typed.analysis_owner()),
            ownership: None,
            marker,
            plan,
            ordinary: None,
            alias: None,
            independent_alias: None,
            private_list_iteration: None,
        });
    }

    /// Only request the completed tape for the same sole rejected source,
    /// when the actual pre/post call receipt already exists.
    pub(super) fn common_outer_end_candidate(
        &self,
        typed: &CompilationUnitTypes,
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<UnitLoanFact> {
        let rows = self.0.borrow();
        let [row] = rows.as_slice() else {
            return None;
        };
        if deferred != [row.marker]
            || !Arc::ptr_eq(&row.typed, typed.analysis_owner())
            || row.ordinary.is_some()
        {
            return None;
        }
        Some(
            row.plan
                .outer_pending
                .first()?
                .common_borrow
                .as_ref()?
                .loan
                .clone(),
        )
    }

    // Only at the ordinary fail-closed boundary, after the completed source
    // traversal committed its original rows and before they are discarded.
    pub(super) fn record_rejected_evidence(
        &self,
        typed: &CompilationUnitTypes,
        deferred: &[UnitOwnershipDeferredFact],
        completed_outer_ends: Option<Vec<UnitDirectCallLoanEndFact>>,
        drops: impl FnOnce() -> Vec<UnitDropFact>,
        preformed_alias: impl FnOnce() -> Option<UnitConditionalAliasCleanup>,
    ) {
        if let [row] = self.0.borrow_mut().as_mut_slice()
            && deferred == [row.marker]
            && Arc::ptr_eq(&row.typed, typed.analysis_owner())
            && row.ordinary.is_none()
        {
            if let Some(borrow) = row
                .plan
                .outer_pending
                .first_mut()
                .and_then(|outer| outer.common_borrow.as_mut())
            {
                let Some(ends) = completed_outer_ends.as_deref() else {
                    return;
                };
                if borrow.seal_completed_end(ends).is_none() {
                    return;
                }
            }
            if row.plan.retained_callback.is_some() {
                row.alias = preformed_alias().map(Box::new);
            }
            row.ordinary = Some(drops());
        }
    }
}

/// Check once and collect one exact mixed edge pair and the original planner's
/// drops from that refused source after validating final types for the same Unit.
/// The returned product still refuses ordinary admission.
pub fn prepare_mixed_loop_cleanup(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
) -> Result<(CompilationUnitOwnership, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    prepare_final_unit(
        sources,
        inputs,
        names,
        environment,
        typed,
        final_types,
        false,
    )
}

/// Stage optional local indexed-return facts in the same final-typed pass.
/// This does not authorize lowering and the exact refusal remains published.
pub(crate) fn prepare_final_unit(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
    publish_indexed_local: bool,
) -> Result<(CompilationUnitOwnership, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    let capture = Capture(
        Default::default(),
        Default::default(),
        inputs
            .iter()
            .map(|input| input.source_id())
            .filter(|source| environment.is_trusted_extension_source(*source))
            .collect(),
    );
    if !final_types.is_same_analysis(typed.types()) {
        return Err(OwnershipCheckingError::MismatchedCompilationUnitTypes);
    }

    let mut owned = check_with_mixed_loop_capture(
        sources,
        inputs,
        names,
        environment,
        typed,
        &capture,
        publish_indexed_local,
    )?;
    let mut rows = capture.0.into_inner();
    let mut private_list_iterations = capture.1.into_inner();
    let proof = if rows.len() == 1 && owned.diagnostics().is_empty() {
        rows.pop().and_then(|mut row| {
            if !Arc::ptr_eq(&row.typed, typed.types().analysis_owner())
                || !owned.is_compatible_with(typed)
                || owned.deferred() != [row.marker]
            {
                return None;
            }
            let drops = row.ordinary.take()?;
            row.plan.seal_outer(&drops)?;
            if !row
                .plan
                .points
                .iter()
                .zip(&row.plan.actions)
                .all(|(point, actions)| {
                    drops
                        .iter()
                        .filter(|fact| fact.point() == *point)
                        .eq(actions.iter())
                })
            {
                return None;
            }
            if let Some(callback) = &row.plan.retained_callback {
                if callback.root != row.plan.generation.0
                    || callback.birth != row.plan.generation.1
                    || !matches!(row.plan.transfer, MixedLoopTransfer::Continue)
                    || !drops
                        .iter()
                        .filter(|fact| fact.point() == UnitDropPoint::CallReturn(callback.call))
                        .eq(std::iter::once(&callback.environment_drop))
                {
                    return None;
                }
                let source = row.marker.expression().source_unit();
                // The original accepted siblings never have their raw rows
                // replaced. Both indexes are built from this one final slice.
                let pos = owned.observed_mixed_loop_position(source, &drops)?;
                if row
                    .alias
                    .as_deref()
                    .is_some_and(|alias| !matches_scoped_alias(alias, callback, source, &drops))
                {
                    return None;
                }
                if let Some(alias) = &row.independent_alias {
                    let origin = alias.scope().source_unit();
                    if origin == source
                        || !matches_scoped_alias(
                            alias,
                            callback,
                            origin,
                            owned.observed_alias_source_drops(origin),
                        )
                    {
                        return None;
                    }
                }
                if row.private_list_iteration.is_none()
                    && private_list_iterations.len() == 1
                    && let Some(receipt) = private_list_iterations.pop()
                    && receipt.matches(typed.types(), source, owned.drops())
                {
                    row.private_list_iteration = Some(Box::new(receipt));
                }
                let mut ordered = owned.drops().to_vec();
                ordered.splice(pos..pos, drops);
                row.ordinary = Some(ordered);
                row.ownership = Some(Arc::clone(owned.mixed_loop_analysis_owner()));
                return Some(row);
            }
            if !owned
                .restore_observed_mixed_loop_drops(row.marker.expression().source_unit(), drops)
            {
                return None;
            }
            row.ownership = Some(Arc::clone(owned.mixed_loop_analysis_owner()));
            Some(row)
        })
    } else {
        None
    };
    Ok((owned, proof))
}

fn matches_scoped_alias(
    alias: &UnitConditionalAliasCleanup,
    callback: &MixedLoopRetainedCallback,
    source: crate::name_resolution::SourceUnitId,
    original: &[UnitDropFact],
) -> bool {
    let [(_, left), (_, right)] = alias.arms();
    let (split, call) = alias.points();
    alias.scope().source_unit() == source
        && split.source_unit() == source
        && call.source_unit() == source
        && call != callback.call
        && left != right
        && left != callback.root
        && right != callback.root
        && alias.arms().iter().all(|(formation, root)| {
            formation.source_unit() == source
                && root.source_unit() == source
                && *formation != callback.formation
        })
        && alias
            .view_end()
            .is_some_and(|end| end.call() == call && end.argument().source_unit() == source)
        && original
            .iter()
            .filter(|drop| **drop == alias.terminal().0)
            .count()
            == 1
}
