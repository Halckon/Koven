//! Source-local planner transaction; no raw ownership plan publication.
use super::super::super::Checker;
#[cfg(test)]
use super::super::liveness;
use super::super::{DropPlanner, OwnedValue, ValueState};
use super::*;
#[cfg(test)]
use crate::ownership_checking::OwnershipCheckingError;
use crate::{
    ast::{ExpressionId, StatementId},
    ownership_checking::UnitIterationExitKind,
};

pub(in super::super::super) struct ArmedSite {
    site: Site,
    tail: StatementId,
}

mod check;
pub(in super::super::super) use check::{Collector, Ready, Stage};
#[derive(Clone, Debug)]
struct OnArm {
    roots: [OwnedValue; 2],
    prior: OwnedValue,
    closure: ExpressionId,
    asap: bool,
}

pub(in super::super) struct Transaction {
    armed: ArmedSite,
    arms: [Option<OnArm>; 2],
    commit: Option<(OwnedValue, UnitDropFact, [ActionHandle; 2])>,
}

fn value(state: &ValueState, symbol: UnitSymbolId) -> Option<&OwnedValue> {
    state
        .position(symbol)
        .and_then(|slot| state.values.get(slot))
}

impl Transaction {
    pub(in super::super::super) fn new(armed: ArmedSite) -> Self {
        Self {
            armed,
            arms: [None, None],
            commit: None,
        }
    }

    pub(in super::super) fn rhs(&self, id: ExpressionId) -> bool {
        self.armed.site.rhs.expression() == id
    }

    pub(in super::super) fn assignment(&self, id: ExpressionId) -> bool {
        self.armed.site.assignment.expression() == id
    }

    pub(in super::super) fn provider(&self, id: UnitStatementId) -> bool {
        self.armed.site.provider == id
    }

    fn arm(
        &mut self,
        side: usize,
        closure: ExpressionId,
        asap: bool,
        state: &ValueState,
    ) -> Option<()> {
        let site = self.armed.site;
        if side > 1
            || self.arms[side].is_some()
            || closure != site.captures[side].lambda().expression()
            || state.closures.get(&site.holder) != Some(&site.initial.expression())
            || state.replacements.as_slice() != [site.holder]
        {
            return None;
        }
        let roots = [
            value(state, site.roots[0])?.clone(),
            value(state, site.roots[1])?.clone(),
        ];
        self.arms[side] = Some(OnArm {
            roots,
            prior: value(state, site.holder)?.clone(),
            closure,
            asap,
        });
        Some(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super::super) enum PlannerRejection {
    #[cfg(test)]
    ForeignOrDeferredInputs,
    #[cfg(test)]
    DeferredBody,
    #[cfg(test)]
    MissingTraversal,
    Arm(usize),
    MissingCommit,
    WrongCompletedState,
    Worker(Role),
    ActionSeal,
    #[cfg(test)]
    TaggedExhaustionCoverage,
}

// A checked conditional candidate is not UnitLoweringFacts. The exact
// obstruction remains attached until a real lane-aware publication validates.
#[cfg(test)]
pub(in super::super::super) struct CheckedCandidate {
    plan: Plan,
    obstruction: Span,
    coverage: super::coverage::FiniteCoverage,
}

#[cfg(test)]
impl CheckedCandidate {
    pub(in super::super::super) fn verifies_role_coverage(&self) -> bool {
        self.coverage.template().descriptor().statement() == self.plan.provider()
            && self.coverage.common() == self.plan.normal()
            && [Role::ZeroThin, Role::CurrentX, Role::CurrentY]
                .iter()
                .all(|role| self.coverage.exit(*role) == self.plan.actions(*role))
            && self.coverage.denies_missing_swapped_duplicate(&self.plan)
    }

    pub(in super::super::super) fn into_parts(self) -> (Plan, Span) {
        (self.plan, self.obstruction)
    }
}

/// Private entry for a jointly checked candidate; not used by ordinary analysis.
/// The only traversal is the real original planner run. Worker suffixes are local.
#[cfg(test)]
pub(in super::super::super) fn plan_selected(
    checker: &Checker<'_>,
    ready: Ready,
) -> Result<Result<CheckedCandidate, PlannerRejection>, OwnershipCheckingError> {
    if !Arc::ptr_eq(checker.typed.analysis_owner(), &ready.owner)
        || !checker.typed.has_valid_type_facts()
        || !checker.checker_deferred.is_empty()
        || !matches!(checker.diagnostics.as_slice(), [only]
            if only.code().to_string() == crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW
                && only.primary_span() == ready.obstruction)
    {
        return Ok(Err(PlannerRejection::ForeignOrDeferredInputs));
    }
    let liveness = liveness::build(checker, true)?;
    if !liveness.deferred.is_empty() {
        return Ok(Err(PlannerRejection::ForeignOrDeferredInputs));
    }
    let mut actual = DropPlanner::new(checker, liveness);
    actual.selected_loop = Some(Box::new(Transaction::new(ready.armed)));
    let actual = actual.run()?;
    if !actual.resource_deferred.is_empty() {
        return Ok(Err(PlannerRejection::DeferredBody));
    }
    let Some(Ok(sealed)) = &actual.completed_selected_loop else {
        return Ok(Err(actual
            .completed_selected_loop
            .and_then(Result::err)
            .unwrap_or(PlannerRejection::MissingTraversal)));
    };
    let provider = sealed.provider();
    let observed = actual.iteration_plans()?;
    let [only] = observed.as_slice() else {
        return Ok(Err(PlannerRejection::TaggedExhaustionCoverage));
    };
    let Some(template) = checker.iterations.get(&provider) else {
        return Ok(Err(PlannerRejection::TaggedExhaustionCoverage));
    };
    let expected = actual
        .iteration_exits
        .iter()
        .map(|(owner, kind, point)| (*owner, *kind, point.into_unit(checker.source_unit)))
        .collect::<Vec<_>>();
    let Some(coverage) =
        super::coverage::FiniteCoverage::validate(sealed, template, only, &expected)
    else {
        return Ok(Err(PlannerRejection::TaggedExhaustionCoverage));
    };
    Ok(Ok(CheckedCandidate {
        plan: sealed.clone(),
        obstruction: ready.obstruction,
        coverage,
    }))
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn observe_selected_arm(
        &mut self,
        split: ExpressionId,
        side: usize,
        tail: Option<ExpressionId>,
        state: &ValueState,
    ) {
        if !self
            .selected_loop
            .as_ref()
            .is_some_and(|txn| txn.rhs(split))
        {
            return;
        }
        let proof = (|| {
            let tail = tail?;
            let closure = self.closure_origin(tail, state).ok()??;
            let asap = self.closure_value_asap(closure, state).ok()??;
            self.selected_loop.as_mut()?.arm(side, closure, asap, state)
        })();
        if proof.is_none() {
            self.selected_loop = None;
            self.completed_selected_loop = Some(Err(PlannerRejection::Arm(side)));
        }
    }

    pub(in super::super) fn commit_selected_holder(
        &mut self,
        assignment: ExpressionId,
        prior: Option<&OwnedValue>,
        old_closure: Option<ExpressionId>,
        start: ActionHandle,
        state: &ValueState,
    ) {
        let proof = (|| {
            let txn = self.selected_loop.as_mut()?;
            let site = txn.armed.site;
            let [Some(left), Some(right)] = &txn.arms else {
                return None;
            };
            let prior = prior?;
            let installed = value(state, site.holder)?;
            if !txn.assignment(assignment)
                || txn.commit.is_some()
                || left.prior != *prior
                || right.prior != *prior
                || left.roots != right.roots
                || old_closure != Some(site.initial.expression())
                || installed.origin != site.assignment_origin
                || state.closures.contains_key(&site.holder)
            {
                return None;
            }
            let end = self.iteration_actions.finite_cleanup_checkpoint();
            let [(_, Action::Drop(retired))] = self
                .iteration_actions
                .exact_cleanup_cut::<1>([&start, &end], site.function.source_unit())?
            else {
                return None;
            };
            txn.commit = Some((installed.clone(), retired, [start, end]));
            Some(())
        })();
        if proof.is_none() {
            self.selected_loop = None;
            self.completed_selected_loop = Some(Err(PlannerRejection::MissingCommit));
        }
    }

    pub(in super::super) fn complete_selected_provider(
        &mut self,
        provider: UnitStatementId,
        incoming: &ValueState,
        completed: &ValueState,
        normal: [ActionHandle; 2],
    ) {
        let Some(txn) = self.selected_loop.take() else {
            return;
        };
        self.completed_selected_loop =
            Some(self.seal_selected_provider(txn, provider, incoming, completed, normal));
    }

    fn seal_selected_provider(
        &mut self,
        txn: Box<Transaction>,
        provider: UnitStatementId,
        incoming: &ValueState,
        completed: &ValueState,
        normal: [ActionHandle; 2],
    ) -> Result<Plan, PlannerRejection> {
        let matching_provider = txn.provider(provider);
        let site = txn.armed.site;
        let [Some(left), Some(right)] = txn.arms else {
            return Err(PlannerRejection::MissingCommit);
        };
        let (installed, prior, first) = txn.commit.ok_or(PlannerRejection::MissingCommit)?;
        if !matching_provider
            || self.completed_selected_loop.is_some()
            || value(incoming, site.holder) != Some(&left.prior)
            || value(completed, site.holder) != Some(&installed)
            || incoming.closures.get(&site.holder) != Some(&site.initial.expression())
            || completed.closures.contains_key(&site.holder)
            || left.roots != right.roots
            || !left.roots.iter().all(|root| {
                value(incoming, root.symbol) == Some(root)
                    && value(completed, root.symbol) == Some(root)
            })
            || !self.authenticates_selected_provider(site, incoming)
            || !self.authenticates_selected_provider(site, completed)
        {
            return Err(PlannerRejection::WrongCompletedState);
        }
        let mut worker = |arm: Option<&OnArm>| {
            let mut state = if arm.is_some() {
                completed.clone()
            } else {
                incoming.clone()
            };
            if let Some(arm) = arm {
                if state.closures.insert(site.holder, arm.closure).is_some()
                    || state.closure_asap.insert(site.holder, arm.asap).is_some()
                {
                    return None;
                }
            }
            let mut lane =
                DropPlanner::with_indices(self.checker, self.liveness.share(), Some(self));
            lane.scope_depth = self.scope_depth;
            lane.owner_observation_enabled = false;
            lane.binding_depths
                .extend(state.values.iter().map(|v| (v.symbol, v.scope_depth)));
            lane.finish_iteration(
                PlannerDropPoint::LoopExit(provider.statement()),
                UnitIterationExitKind::Exhaustion,
                &mut state,
            );
            lane.drop_loop_exit(provider.statement(), &mut state);
            if !lane.statement(txn.armed.tail, &mut state).ok()?
                || !lane.resource_deferred.is_empty()
                || !state.iterations.is_empty()
                || [site.holder, site.roots[0], site.roots[1]]
                    .iter()
                    .any(|s| value(&state, *s).is_some())
            {
                return None;
            }
            Some(lane.iteration_actions)
        };
        let zero = worker(None).ok_or(PlannerRejection::Worker(Role::ZeroThin))?;
        let x = worker(Some(&left)).ok_or(PlannerRejection::Worker(Role::CurrentX))?;
        let y = worker(Some(&right)).ok_or(PlannerRejection::Worker(Role::CurrentY))?;
        Plan::seal(
            self.checker.typed,
            site,
            &self.iteration_actions,
            prior,
            [[&first[0], &first[1]], [&normal[0], &normal[1]]],
            [
                WorkerLane {
                    role: Role::ZeroThin,
                    source: &zero,
                },
                WorkerLane {
                    role: Role::CurrentX,
                    source: &x,
                },
                WorkerLane {
                    role: Role::CurrentY,
                    source: &y,
                },
            ],
        )
        .ok_or(PlannerRejection::ActionSeal)
    }
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn arm_finite_mode(&mut self, ready: Ready) {
        self.selected_loop = Some(Box::new(Transaction::new(ready.armed)));
    }

    pub(in super::super) fn finite_mode_seal(
        &mut self,
        iterations: &[crate::ownership_checking::UnitIterationOwnershipPlan],
    ) -> Option<Plan> {
        let mut plan = self.completed_selected_loop.take()?.ok()?;
        let provider = plan.provider();
        let [observed] = iterations else {
            return None;
        };
        let template = self.checker.iterations.get(&provider)?;
        let expected = self
            .iteration_exits
            .iter()
            .map(|(owner, kind, point)| (*owner, *kind, point.into_unit(self.checker.source_unit)))
            .collect::<Vec<_>>();
        let coverage =
            super::coverage::FiniteCoverage::validate(&plan, template, observed, &expected)?;
        if coverage.template() != template || coverage.common() != plan.normal() {
            return None;
        }
        plan.template = Some(Box::new(coverage.template().clone()));
        Some(plan)
    }
}
