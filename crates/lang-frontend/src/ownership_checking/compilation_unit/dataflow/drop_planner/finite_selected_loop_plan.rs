//! Structural seal for independent exact loop cleanup streams.
//!
//! Ordinary recognition/admission and actual branch/body transactions are
//! intentionally not wired here. No diagnostic or publication change.
use super::{
    PlannerDropPoint,
    action_source::{ActionHandle, ActionSource},
};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action,
    },
    source::{SourceId, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitItemId, UnitStatementId},
};
#[cfg(test)]
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Set of independently sealed runtime exhaustion cohorts.
pub enum Role {
    /// No element has been delivered and the holder is thin.
    ZeroThin,
    /// The current holder captures the first owned root.
    CurrentX,
    /// The current holder captures the second owned root.
    CurrentY,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) function: UnitItemId,
    pub(super) scope: UnitStatementId,
    pub(super) provider: UnitStatementId,
    pub(super) body: UnitStatementId,
    pub(super) source_file: SourceId,
    pub(super) provider_source: UnitSymbolId,
    pub(super) element: UnitSymbolId,
    pub(super) holder: UnitSymbolId,
    pub(super) initial: UnitExpressionId,
    pub(super) assignment: UnitExpressionId,
    pub(super) rhs: UnitExpressionId,
    pub(super) terminal: UnitExpressionId,
    pub(super) tail: UnitStatementId,
    pub(super) prior_origin: Span,
    pub(super) assignment_origin: Span,
    pub(super) root_origins: [Span; 2],
    pub(super) roots: [UnitSymbolId; 2],
    pub(super) captures: [UnitClosureCaptureDescriptor; 2],
}

impl Site {
    fn qualified(self) -> bool {
        let source = self.function.source_unit();
        if [self.scope, self.provider, self.body, self.tail]
            .iter()
            .any(|s| s.source_unit() != source)
            || [self.initial, self.assignment, self.rhs, self.terminal]
                .iter()
                .any(|e| e.source_unit() != source)
            || [
                self.prior_origin,
                self.assignment_origin,
                self.root_origins[0],
                self.root_origins[1],
            ]
            .iter()
            .any(|span| span.source_id() != self.source_file)
            || self.scope == self.provider
            || self.scope == self.body
            || self.body == self.provider
            || self.initial == self.assignment
            || self.assignment == self.rhs
            || self.rhs == self.terminal
            || self.captures[0].lambda() == self.captures[1].lambda()
        {
            return false;
        }
        let symbols = [
            self.provider_source,
            self.element,
            self.holder,
            self.roots[0],
            self.roots[1],
        ];
        if symbols
            .iter()
            .enumerate()
            .any(|(i, key)| key.source_unit() != source || symbols[..i].contains(key))
        {
            return false;
        }
        self.captures.iter().zip(self.roots).all(|(capture, root)| {
            capture.lambda().source_unit() == source
                && capture.reference_span().source_id() == self.source_file
                && capture.source() == UnitClosureCaptureSource::Symbol(root)
                && capture.mode() == ClosureCaptureMode::Shared
                && capture.effect() == ClosureCaptureEffect::Borrow
                && capture.borrow_kind() == Some(LoanKind::Shared)
        })
    }

    fn drop_matches(
        self,
        fact: UnitDropFact,
        point: UnitDropPoint,
        symbol: UnitSymbolId,
        origin: Span,
    ) -> bool {
        fact.point() == point
            && fact.target() == UnitDropTarget::Named(symbol)
            && fact.value_origin() == origin
            && !fact.is_conditional_temporary()
    }
}

type LocatedAction = (UnitDropPoint, Action);

/// One actual isolated worker source and its asserted finite role. An action
/// source can be borrowed only long enough to capture its authentic ordinals.
pub(super) struct WorkerLane<'a> {
    pub(super) role: Role,
    pub(super) source: &'a ActionSource,
}

/// Authentication of the completed body edge, distinct from exhaustion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backedge {
    Fallthrough,
    Continue(UnitExpressionId),
}
impl Backedge {
    fn point(self, site: Site) -> UnitDropPoint {
        match self {
            Self::Fallthrough => UnitDropPoint::AfterStatement(site.body),
            Self::Continue(jump) => UnitDropPoint::ControlTransfer(jump),
        }
    }

    fn kind(self) -> crate::ownership_checking::UnitIterationExitKind {
        use crate::ownership_checking::UnitIterationExitKind as Exit;
        match self {
            Self::Fallthrough => Exit::Fallthrough,
            Self::Continue(jump) => Exit::Continue(jump),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// Exact finite source-qualified role coverage; frontend-issued only.
pub struct Plan {
    template: Option<Box<crate::ownership_checking::UnitIterationOwnershipPlan>>,
    typed_owner: Arc<()>,
    site: Site,
    prior: UnitDropFact,
    backedge: Backedge,
    normal: [LocatedAction; 2],
    zero: [LocatedAction; 5],
    selected: [[LocatedAction; 6]; 2],
}

fn selected(
    site: Site,
    actions: &[LocatedAction; 6],
    side: usize,
    at_exit: UnitDropPoint,
    returned: UnitDropPoint,
) -> bool {
    let [finish, end, unselected, contained, holder, retained] = actions;
    (*finish == (at_exit, Action::FinishProvider(site.provider)))
        && (*end == (at_exit, Action::EndSource(site.provider)))
        && matches!(unselected, (point, Action::Drop(fact)) if *point == at_exit
            && site.drop_matches(*fact, at_exit, site.roots[1 - side], site.root_origins[1 - side]))
        && *contained
            == (
                returned,
                Action::EndCaptureLoan {
                    closure: site.captures[side].lambda(),
                    source: UnitClosureCaptureSource::Symbol(site.roots[side]),
                },
            )
        && matches!(holder, (point, Action::Drop(fact)) if *point == returned
            && site.drop_matches(*fact, returned, site.holder, site.assignment_origin))
        && matches!(retained, (point, Action::Drop(fact)) if *point == returned
            && site.drop_matches(*fact, returned, site.roots[side], site.root_origins[side]))
}

impl Plan {
    /// Canonical role ordering; exact complete workers, not a selected slice of
    /// a flat stream. The common cleanup cover must be all actions at the real
    /// body finish point in the parent stream.
    pub(super) fn seal(
        typed: &CompilationUnitTypes,
        site: Site,
        backedge: Backedge,
        parent: &ActionSource,
        prior: UnitDropFact,
        cuts: [[&ActionHandle; 2]; 2],
        lanes: [WorkerLane<'_>; 3],
    ) -> Option<Self> {
        if !site.qualified()
            || lanes.each_ref().map(|lane| lane.role)
                != [Role::ZeroThin, Role::CurrentX, Role::CurrentY]
        {
            return None;
        }
        let [zero, left, right] = lanes.map(|lane| lane.source);
        if parent.shares_action_identity(zero)
            || parent.shares_action_identity(left)
            || parent.shares_action_identity(right)
            || zero.shares_action_identity(left)
            || zero.shares_action_identity(right)
            || left.shares_action_identity(right)
        {
            return None;
        }
        let source = site.function.source_unit();
        let old_point = PlannerDropPoint::AfterExpression(site.rhs.expression());
        let body_point = backedge.point(site);
        let old_uses = parent.exact_cleanup_cut::<1>(cuts[0], source)?;
        let normal = parent.exact_cleanup_cut::<2>(cuts[1], source)?;
        #[cfg(test)]
        eprintln!(
            "finite parent exact cuts: old={old_uses:?} normal={normal:?} expected old_point={old_point:?} body_point={body_point:?}"
        );
        if !cuts[0][1].same_record(cuts[1][0]) && !cuts[0][1].precedes(cuts[1][0]) {
            return None;
        }
        if old_uses != [(old_point.into_unit(source), Action::Drop(prior))]
            || !site.drop_matches(
                prior,
                old_point.into_unit(source),
                site.holder,
                site.prior_origin,
            )
            || normal
                != [
                    (
                        body_point,
                        Action::EndBinding {
                            statement: site.provider,
                            symbol: site.element,
                        },
                    ),
                    (body_point, Action::EndElement(site.provider)),
                ]
        {
            return None;
        }

        let zero = zero.exact_worker_cleanups::<5>(source)?;
        let left = left.exact_worker_cleanups::<6>(source)?;
        let right = right.exact_worker_cleanups::<6>(source)?;
        #[cfg(test)]
        eprintln!("finite exact worker streams: zero={zero:?} x={left:?} y={right:?}");
        let at_exit = UnitDropPoint::LoopExit(site.provider);
        let returned = UnitDropPoint::CallReturn(site.terminal);
        let [finish, end, y, x, thin] = &zero;
        if *finish != (at_exit, Action::FinishProvider(site.provider))
            || *end != (at_exit, Action::EndSource(site.provider))
            || !matches!(y, (point, Action::Drop(fact)) if *point == at_exit && site.drop_matches(*fact, at_exit, site.roots[1], site.root_origins[1]))
            || !matches!(x, (point, Action::Drop(fact)) if *point == at_exit && site.drop_matches(*fact, at_exit, site.roots[0], site.root_origins[0]))
            || !matches!(thin, (point, Action::Drop(fact)) if *point == returned && site.drop_matches(*fact, returned, site.holder, site.prior_origin))
            || !selected(site, &left, 0, at_exit, returned)
            || !selected(site, &right, 1, at_exit, returned)
        {
            return None;
        }
        Some(Self {
            template: None,
            typed_owner: typed.analysis_owner().clone(),
            site,
            backedge,
            prior,
            normal,
            zero,
            selected: [left, right],
        })
    }

    /// The actual common provider template, with no flat selected cleanup.
    pub fn provider_template(
        &self,
    ) -> Option<&crate::ownership_checking::UnitIterationOwnershipPlan> {
        self.template.as_deref()
    }

    /// Verify the exact typed unit and qualified provider owner.
    pub fn authenticated(
        &self,
        typed: &CompilationUnitTypes,
        function: UnitItemId,
        provider: UnitStatementId,
    ) -> Option<&Self> {
        (Arc::ptr_eq(&self.typed_owner, typed.analysis_owner())
            && self.site.function == function
            && self.site.provider == provider)
            .then_some(self)
    }

    /// The exact function body owner, not a lambda or other instance.
    pub fn function(&self) -> UnitItemId {
        self.site.function
    }

    /// Source-qualified provider statement.
    pub fn provider(&self) -> UnitStatementId {
        self.site.provider
    }

    /// The qualified loop body, named element, and named source.
    pub fn provider_binding(&self) -> (UnitStatementId, UnitSymbolId, UnitSymbolId) {
        (self.site.body, self.site.element, self.site.provider_source)
    }

    /// The exact enclosing block, tail statement, and invocation expression.
    pub fn terminal_inputs(&self) -> (UnitStatementId, UnitStatementId, UnitExpressionId) {
        (self.site.scope, self.site.tail, self.site.terminal)
    }

    /// The two qualified physical formation expressions, x then y.
    pub fn formations(&self) -> [UnitExpressionId; 2] {
        self.site.captures.map(|capture| capture.lambda())
    }

    /// The holder, the two distinct owned roots, and replacement RHS.
    pub fn holder_inputs(&self) -> (UnitSymbolId, [UnitSymbolId; 2], UnitExpressionId) {
        (self.site.holder, self.site.roots, self.site.rhs)
    }

    /// The actual thin-holder retirement after a normally completed first RHS.
    pub fn retire_first(&self) -> UnitDropFact {
        self.prior
    }

    /// Exact checked body completion; tagged independently of provider exhaustion.
    pub fn completed_edge(
        &self,
    ) -> (
        crate::ownership_checking::UnitIterationExitKind,
        UnitDropPoint,
    ) {
        (self.backedge.kind(), self.backedge.point(self.site))
    }

    /// The exact shared cleanup for the checked body-completion edge.
    pub fn normal(&self) -> &[(UnitDropPoint, Action)] {
        &self.normal
    }

    /// Ordered, source-qualified exhaustion and terminal actions for this role.
    pub fn actions(&self, role: Role) -> &[(UnitDropPoint, Action)] {
        match role {
            Role::ZeroThin => &self.zero,
            Role::CurrentX => &self.selected[0],
            Role::CurrentY => &self.selected[1],
        }
    }
}

/// Once per Unit; any duplicate exact scope/provider fails the candidate set.
#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct Index(BTreeMap<(UnitItemId, UnitStatementId), Plan>);

#[cfg(test)]
impl Index {
    pub(super) fn build(plans: impl IntoIterator<Item = Plan>) -> Option<Self> {
        let mut index = BTreeMap::new();
        for plan in plans {
            if index
                .insert((plan.site.function, plan.site.provider), plan)
                .is_some()
            {
                return None;
            }
        }
        Some(Self(index))
    }

    pub(super) fn get(
        &self,
        typed: &CompilationUnitTypes,
        item: UnitItemId,
        provider: UnitStatementId,
    ) -> Option<&Plan> {
        self.0
            .get(&(item, provider))?
            .authenticated(typed, item, provider)
    }
}

#[cfg(test)]
mod cuts {
    //! Structural tests only; producer integration must supply real worker
    //! streams and source-backed shape separately.
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn action_cuts_refuse_foreign_reversed_extra_and_replayed_roles() {
        let fixture = Fixture::standard_source(
            "finite-cut-source.ko",
            "fun entry() { for (_ in listOf(true)) {} }",
            false,
        );
        let source = fixture.source(0);
        let (statement, _) = fixture.parsed[0]
            .ast()
            .statements()
            .iter()
            .find(|(_, node)| matches!(node.payload(), crate::parser::Statement::For { .. }))
            .unwrap();
        let point = PlannerDropPoint::LoopExit(statement);
        let provider = UnitStatementId::new(source, statement);

        let mut first = ActionSource::default();
        let mut second = ActionSource::default();
        let start = first.finite_cleanup_checkpoint();
        let foreign = second.finite_cleanup_checkpoint();
        first.push((point, Action::FinishProvider(provider)));
        let middle = first.finite_cleanup_checkpoint();
        first.push((point, Action::EndSource(provider)));
        let end = first.finite_cleanup_checkpoint();
        second.push((point, Action::EndSource(provider)));
        second.push((point, Action::FinishProvider(provider)));

        let a = first
            .exact_cleanup_cut::<2>([&start, &end], source)
            .unwrap();
        assert_eq!(
            a,
            [
                (
                    UnitDropPoint::LoopExit(provider),
                    Action::FinishProvider(provider)
                ),
                (
                    UnitDropPoint::LoopExit(provider),
                    Action::EndSource(provider)
                )
            ]
        );
        assert!(
            first
                .exact_cleanup_cut::<2>([&foreign, &end], source)
                .is_none()
        );
        assert!(
            first
                .exact_cleanup_cut::<2>([&end, &start], source)
                .is_none()
        );
        assert!(
            first
                .exact_cleanup_cut::<1>([&start, &end], source)
                .is_none()
        );
        assert!(
            first
                .exact_cleanup_cut::<2>([&middle, &end], source)
                .is_none()
        );
        assert_ne!(second.exact_worker_cleanups::<2>(source).unwrap(), a);
        assert!(first.shares_action_identity(&first));
        assert!(!first.shares_action_identity(&second));
    }
}

pub(in super::super) mod coverage;
mod produce;
mod recognize;
pub(super) use produce::IsolatedBreakRoot;
pub(in super::super) use produce::Ready;
pub(in super::super) use produce::ScopedBreakReceipt;
pub(super) use produce::Transaction;
pub(in super::super) use produce::plan_conditional_break;
#[cfg(test)]
pub(in super::super) use produce::plan_selected;
pub(in super::super) use produce::{Collector, PlannerRejection, Stage};
