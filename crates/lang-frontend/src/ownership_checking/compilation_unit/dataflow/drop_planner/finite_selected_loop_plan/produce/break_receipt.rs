//! Exact private alternative coverage; no ordinary Unit facts.
use super::super::super::PlannerDropFact;
use super::*;
use crate::ownership_checking::{
    OwnershipBindingKind, UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
};
use crate::type_checking::{
    IterationProvider, ParameterMode, SequentialContainerKind, UnitSequentialIterationBinding,
};

pub(in super::super::super::super) struct ScopedBreakReceipt {
    site: Site,
    jump: UnitExpressionId,
    owner: Arc<()>,
    zero: [LocatedAction; 5],
    zero_actions: ActionSource,
    parent: ActionSource,
    parent_facts: Vec<PlannerDropFact>,
    taken: [TakenReceipt; 2],
    scope: [BreakScopeCut; 2],
    template: UnitIterationOwnershipPlan,
}

pub(super) struct BreakAuthority {
    pub(super) jump: UnitExpressionId,
    pub(super) owner: Arc<()>,
}

struct TakenReceipt {
    closure: UnitExpressionId,
    root: UnitSymbolId,
    branch: UnitDropFact,
    prior: UnitDropFact,
    jump: [LocatedAction; 4],
    terminal: [LocatedAction; 3],
    parent_drop: ParentBranchDrop,
    actions: ActionSource,
}

impl ScopedBreakReceipt {
    pub(in super::super::super::super) fn refine_jump(&self) -> UnitExpressionId {
        self.jump
    }

    pub(in super::super::super::super) fn refine_template(&self) -> &UnitIterationOwnershipPlan {
        &self.template
    }

    pub(in super::super::super::super) fn refine_slots(
        &self,
    ) -> (
        UnitExpressionId,
        UnitSymbolId,
        [UnitSymbolId; 2],
        UnitExpressionId,
        UnitExpressionId,
    ) {
        (
            self.site.initial,
            self.site.holder,
            self.site.roots,
            self.site.rhs,
            self.site.terminal,
        )
    }

    pub(in super::super::super::super) fn refine_zero(&self) -> &[LocatedAction; 5] {
        &self.zero
    }

    pub(in super::super::super::super) fn refine_taken(
        &self,
        side: usize,
    ) -> Option<(
        UnitDropFact,
        UnitDropFact,
        &[LocatedAction; 4],
        &[LocatedAction; 3],
    )> {
        let arm = self.taken.get(side)?;
        Some((arm.branch, arm.prior, &arm.jump, &arm.terminal))
    }

    pub(in super::super::super::super) fn owns_typed_identity(&self, other: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.owner, other)
    }

    pub(in super::super::super::super) fn reader_formations(
        &self,
    ) -> (UnitItemId, [UnitClosureCaptureDescriptor; 2]) {
        (self.site.function, self.site.captures)
    }

    pub(in super::super::super::super) fn provider(&self) -> UnitStatementId {
        self.site.provider
    }

    pub(in super::super::super::super) fn authenticates_template(
        &self,
        template: &UnitIterationOwnershipPlan,
    ) -> bool {
        self.template == *template && self.template_matches(template)
    }
    pub(super) fn seal(
        site: Site,
        authority: BreakAuthority,
        prefix: BreakPrefix,
        parent: ActionSource,
        parent_facts: Vec<PlannerDropFact>,
        scope: [BreakScopeCut; 2],
        template: UnitIterationOwnershipPlan,
    ) -> Option<Self> {
        let [left, right] = prefix.arms;
        let source = site.function.source_unit();
        let arm = |arm: BreakArm| {
            let [branch] = arm.rows.try_into().ok()?;
            let [prior] = arm.commit.try_into().ok()?;
            let branch: PlannerDropFact = branch;
            let prior: PlannerDropFact = prior;
            Some(TakenReceipt {
                closure: UnitExpressionId::new(source, arm.closure),
                root: arm.root.symbol,
                branch: branch.into_unit(source),
                prior: prior.into_unit(source),
                jump: arm.jump.try_into().ok()?,
                terminal: arm.terminal.try_into().ok()?,
                parent_drop: arm.parent_drop,
                actions: arm.actions?,
            })
        };
        let (zero_actions, _zero_first, zero) = prefix.zero;
        let result = Self {
            parent,
            parent_facts,
            scope,
            template,
            zero_actions,
            site,
            jump: authority.jump,
            owner: authority.owner,
            zero: zero.try_into().ok()?,
            taken: [arm(left)?, arm(right)?],
        };
        (result.matches_typed_rows()
            && result.authenticates_original_sinks()
            && result.residual_projection().is_some())
        .then_some(result)
    }

    fn template_matches(&self, template: &UnitIterationOwnershipPlan) -> bool {
        let site = self.site;
        let descriptor = template.descriptor();
        matches!(template.bindings(), [binding]
            if binding.symbol() == site.element && binding.kind() == OwnershipBindingKind::Shared)
            && descriptor.statement() == site.provider
            && descriptor.source().source_unit() == site.function.source_unit()
            && descriptor.provider() == IterationProvider::Sequential(SequentialContainerKind::List)
            && descriptor.binding() == &UnitSequentialIterationBinding::Name(site.element)
            && descriptor.delivery() == ParameterMode::Borrow
            && template.source_access() == UnitIterationSourceAccess::Shared
            && matches!(template.source(), Some(UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == site.provider_source)
            && template.exits().is_empty()
    }

    // This is only an immutable mirror-pair view. No ordinary query,
    // ActionSource observation, or product validator consumes it.
    fn residual_projection(&self) -> Option<Vec<UnitDropFact>> {
        let [start, end] = &self.scope;
        let [left, right] = self.taken.each_ref().map(|arm| &arm.parent_drop);
        if !self.template_matches(&self.template)
            || !self.verifies_parent_handles([left, right])
            || left.fact_ordinal != start.flat
            || right.fact_ordinal != start.flat.checked_add(1)?
            || end.flat != start.flat.checked_add(2)?
            || end.flat > self.parent_facts.len()
        {
            return None;
        }
        let source = self.site.function.source_unit();
        let from_actions = self
            .parent
            .conditional_break_cut_residue(
                [&start.action, &end.action],
                [&left.emitted, &right.emitted],
                source,
            )?
            .filter_map(|(_, action)| match action {
                Action::Drop(drop) => Some(*drop),
                _ => None,
            });
        let flat = self.parent_facts[..start.flat]
            .iter()
            .chain(&self.parent_facts[end.flat..])
            .map(|fact| fact.into_unit(source))
            .collect::<Vec<_>>();
        from_actions.eq(flat.iter().copied()).then_some(flat)
    }

    pub(super) fn with_finalized_actual_residual(
        self,
        planner: DropPlanner<'_, '_>,
    ) -> Result<IsolatedCheck, String> {
        let source = self.site.function.source_unit();
        if [
            &self.parent,
            &self.zero_actions,
            &self.taken[0].actions,
            &self.taken[1].actions,
        ]
        .into_iter()
        .any(|actions| actions.shares_action_identity(&planner.iteration_actions))
            || !self
                .residual_projection()
                .is_some_and(|rows| rows.is_empty())
        {
            return Err("selected root was not isolated from actual residual".into());
        }
        let handles = planner.iteration_actions.conditional_break_drop_handles();
        if !handles
            .iter()
            .map(|(_, _, drop)| *drop)
            .eq(planner.facts.iter().map(|drop| drop.into_unit(source)))
        {
            return Err("original residual action and flat mirrors differ".into());
        }
        let residual = super::super::super::analysis::finish_analyzed_planner(planner, Vec::new())
            .map_err(|error| format!("ordinary residual finalizer: {error:?}"))?;
        let [observation] = residual.loan_action_observations.as_slice() else {
            return Err("missing actual residual action observation".into());
        };
        if !residual.deferred.is_empty()
            || !handles
                .iter()
                .map(|(_, _, drop)| *drop)
                .eq(residual.drops.iter().copied())
            || handles.iter().any(|(handle, point, drop)| {
                !handle.resolves_finished_drop(observation, *point, *drop)
            })
            || residual
                .iterations
                .iter()
                .any(|plan| plan.descriptor().statement() == self.site.provider)
        {
            return Err(
                "residual finalization lost an original identity or published alternate provider"
                    .into(),
            );
        }
        Ok(IsolatedCheck {
            scoped: self,
            residual,
        })
    }

    fn verifies_parent_handles(&self, [left, right]: [&ParentBranchDrop; 2]) -> bool {
        let source = self.site.function.source_unit();
        left.fact_ordinal < right.fact_ordinal
            && left.emitted.precedes(&right.emitted)
            && [left, right]
                .into_iter()
                .enumerate()
                .all(|(index, witness)| {
                    let arm = &self.taken[index];
                    let [start, stop] = &witness.append;
                    witness.emitted.same_record(start)
                        && self
                            .parent_facts
                            .get(witness.fact_ordinal)
                            .is_some_and(|fact| fact.into_unit(source) == arm.branch)
                        && self.parent.exact_cleanup_cut::<1>([start, stop], source)
                            == Some([(arm.branch.point(), Action::Drop(arm.branch))])
                })
    }

    fn authenticates_original_sinks(&self) -> bool {
        let source = self.site.function.source_unit();
        let sinks = [
            &self.parent,
            &self.zero_actions,
            &self.taken[0].actions,
            &self.taken[1].actions,
        ];
        sinks.iter().enumerate().all(|(i, sink)| {
            sinks[..i]
                .iter()
                .all(|other| !sink.shares_action_identity(other))
        }) && self
            .zero_actions
            .exact_worker_cleanups::<5>(source)
            .as_ref()
            == Some(&self.zero)
            && self.taken.iter().all(|arm| {
                arm.actions
                    .exact_worker_cleanups::<8>(source)
                    .is_some_and(|rows| {
                        rows[0] == (arm.prior.point(), Action::Drop(arm.prior))
                            && rows[1..5] == arm.jump
                            && rows[5..] == arm.terminal
                    })
            })
            && self
                .verifies_parent_handles([&self.taken[0].parent_drop, &self.taken[1].parent_drop])
    }

    fn matches_typed_rows(&self) -> bool {
        let site = self.site;
        let exit = UnitDropPoint::LoopExit(site.provider);
        let returned = UnitDropPoint::CallReturn(site.terminal);
        let jump = UnitDropPoint::ControlTransfer(self.jump);
        let [finish, source, y, x, thin] = &self.zero;
        self.jump.source_unit() == site.function.source_unit()
            && site.qualified()
            && *finish == (exit, Action::FinishProvider(site.provider))
            && *source == (exit, Action::EndSource(site.provider))
            && break_drop_matches(site, y, exit, site.roots[1], site.root_origins[1])
            && break_drop_matches(site, x, exit, site.roots[0], site.root_origins[0])
            && break_drop_matches(site, thin, returned, site.holder, site.prior_origin)
            && self.taken.iter().enumerate().all(|(side, arm)| {
                let other = 1 - side;
                arm.closure == site.captures[side].lambda()
                    && arm.root == site.roots[side]
                    && site.drop_matches(
                        arm.branch,
                        UnitDropPoint::BranchExit {
                            control: site.rhs,
                            branch: side,
                        },
                        site.roots[other],
                        site.root_origins[other],
                    )
                    && site.drop_matches(
                        arm.prior,
                        UnitDropPoint::AfterExpression(site.rhs),
                        site.holder,
                        site.prior_origin,
                    )
                    && arm.jump
                        == [
                            (
                                jump,
                                Action::EndBinding {
                                    statement: site.provider,
                                    symbol: site.element,
                                },
                            ),
                            (jump, Action::EndElement(site.provider)),
                            (jump, Action::FinishProvider(site.provider)),
                            (jump, Action::EndSource(site.provider)),
                        ]
                    && arm.terminal[0]
                        == (
                            returned,
                            Action::EndCaptureLoan {
                                closure: arm.closure,
                                source: UnitClosureCaptureSource::Symbol(arm.root),
                            },
                        )
                    && break_drop_matches(
                        site,
                        &arm.terminal[1],
                        returned,
                        site.holder,
                        site.assignment_origin,
                    )
                    && break_drop_matches(
                        site,
                        &arm.terminal[2],
                        returned,
                        arm.root,
                        site.root_origins[side],
                    )
            })
    }
}

impl std::fmt::Debug for ScopedBreakReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScopedBreakReceipt")
            .field("provider", &self.site.provider)
            .field("jump", &self.jump)
            .field(
                "parent_ordinals",
                &self
                    .taken
                    .each_ref()
                    .map(|arm| arm.parent_drop.fact_ordinal),
            )
            .field("parent_facts", &self.parent_facts.len())
            .finish_non_exhaustive()
    }
}

pub(in super::super::super::super) struct IsolatedCheck {
    pub(in super::super::super::super) scoped: ScopedBreakReceipt,
    residual: super::super::super::Analysis,
}

impl IsolatedCheck {
    pub(in super::super::super::super) fn into_partition(
        self,
    ) -> (ScopedBreakReceipt, super::super::super::Analysis) {
        (self.scoped, self.residual)
    }
}

impl std::fmt::Debug for IsolatedCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IsolatedCheck")
            .field("scoped", &self.scoped)
            .field("finalized_residual_facts", &self.residual.drops.len())
            .field(
                "action_regions",
                &self
                    .residual
                    .loan_action_observations
                    .iter()
                    .map(|v| v.regions().len())
                    .sum::<usize>(),
            )
            .finish_non_exhaustive()
    }
}
