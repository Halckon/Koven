//! Source-local planner transaction; no raw ownership plan publication.
use super::super::super::Checker;
use super::super::liveness;
use super::super::{DropPlanner, OwnedValue, ValueState};
use super::*;
use crate::ast::{ExpressionId, StatementId};
use crate::ownership_checking::OwnershipCheckingError;
use crate::parser::Expression;

pub(in super::super::super) struct ArmedSite {
    site: Site,
    tail: StatementId,
    jump: Option<ExpressionId>,
    continue_jump: Option<ExpressionId>,
}

mod check;
pub(super) mod continue_cut;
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
    continue_watch: Option<continue_cut::Watch>,
    arms: [Option<OnArm>; 2],
    commit: Option<(OwnedValue, UnitDropFact, [ActionHandle; 2])>,
    break_prefix: Option<Result<BreakPrefix, &'static str>>,
    break_scope_completed: Option<[BreakScopeCut; 2]>,
    break_scope_start: Option<BreakScopeCut>,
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
            continue_watch: None,
            arms: [None, None],
            commit: None,
            break_prefix: None,
            break_scope_completed: None,
            break_scope_start: None,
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
    if ready.armed.jump.is_some()
        || !Arc::ptr_eq(checker.typed.analysis_owner(), &ready.owner)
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
        self.completed_selected_loop = Some(self.seal_selected_provider(
            txn,
            provider,
            incoming,
            completed,
            normal,
            Backedge::Fallthrough,
        ));
    }

    fn seal_selected_provider(
        &mut self,
        txn: Box<Transaction>,
        provider: UnitStatementId,
        incoming: &ValueState,
        completed: &ValueState,
        normal: [ActionHandle; 2],
        backedge: Backedge,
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
            if let Some(arm) = arm
                && (state.closures.insert(site.holder, arm.closure).is_some()
                    || state.closure_asap.insert(site.holder, arm.asap).is_some())
            {
                return None;
            }
            self.plan_exhaustion_suffix(
                provider,
                txn.armed.tail,
                state,
                [site.holder, site.roots[0], site.roots[1]],
            )
        };
        let zero = worker(None).ok_or(PlannerRejection::Worker(Role::ZeroThin))?;
        let x = worker(Some(&left)).ok_or(PlannerRejection::Worker(Role::CurrentX))?;
        let y = worker(Some(&right)).ok_or(PlannerRejection::Worker(Role::CurrentY))?;
        Plan::seal(
            self.checker.typed,
            site,
            backedge,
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
        let mut transaction = Transaction::new(ready.armed);
        transaction.arm_continue(self.checker);
        self.selected_loop = Some(Box::new(transaction));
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

type ZeroBreakActions = (ActionSource, ActionHandle, Vec<LocatedAction>);

struct BreakPrefix {
    zero: ZeroBreakActions,
    arms: [BreakArm; 2],
}

struct BreakScopeCut {
    flat: usize,
    action: ActionHandle,
}

struct ParentBranchDrop {
    fact_ordinal: usize,
    append: [ActionHandle; 2],
    emitted: ActionHandle,
}

struct BreakArm {
    closure: ExpressionId,
    root: OwnedValue,
    state: ValueState,
    rows: Vec<super::super::PlannerDropFact>,
    parent_drop: ParentBranchDrop,
    actions: Option<ActionSource>,
    commit: Vec<super::super::PlannerDropFact>,
    jump: Vec<(UnitDropPoint, Action)>,
    terminal: Vec<(UnitDropPoint, Action)>,
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn is_selected_break_prefix(&self, provider: UnitStatementId) -> bool {
        self.selected_loop
            .as_ref()
            .is_some_and(|txn| txn.armed.jump.is_some() && txn.provider(provider))
    }

    pub(in super::super) fn conditional_break_provider_completed(
        &self,
        provider: UnitStatementId,
    ) -> bool {
        self.selected_loop.as_ref().is_some_and(|txn| {
            txn.provider(provider)
                && txn.armed.jump.is_some()
                && matches!(txn.break_prefix, Some(Ok(_)))
        })
    }

    pub(in super::super) fn start_conditional_break_scope(&mut self, scope: StatementId) {
        if let Some(txn) = self
            .selected_loop
            .as_mut()
            .filter(|txn| txn.armed.jump.is_some() && txn.armed.site.scope.statement() == scope)
        {
            assert!(txn.break_scope_start.is_none());
            txn.break_scope_start = Some(BreakScopeCut {
                flat: self.facts.len(),
                action: self.iteration_actions.finite_cleanup_checkpoint(),
            });
        }
    }

    pub(in super::super) fn complete_conditional_break_scope(
        &mut self,
        scope: StatementId,
        provider: StatementId,
        remaining: &[StatementId],
    ) -> Option<bool> {
        let txn = self
            .selected_loop
            .as_mut()
            .filter(|txn| txn.armed.jump.is_some())?;
        let Some(Ok(_)) = txn.break_prefix.as_ref() else {
            return None;
        };
        let site = txn.armed.site;
        if site.scope.statement() != scope || site.provider.statement() != provider {
            return None;
        }
        let complete = txn.break_scope_completed.is_none()
            && remaining == [site.tail.statement()]
            && txn.break_scope_start.is_some();
        if complete {
            txn.break_scope_completed = Some([
                txn.break_scope_start
                    .take()
                    .expect("observed owning scope entry"),
                BreakScopeCut {
                    flat: self.facts.len(),
                    action: self.iteration_actions.finite_cleanup_checkpoint(),
                },
            ]);
        }
        if !complete {
            txn.break_prefix = Some(Err("unexpected remainder after owned analyzed scope"));
        }
        Some(complete)
    }

    pub(in super::super) fn capture_selected_break_prefix(
        &mut self,
        zero: ValueState,
        mut entered: ValueState,
    ) -> Result<(), OwnershipCheckingError> {
        let mut txn = self.selected_loop.take().expect("exact active prefix");
        let result: Result<Result<BreakPrefix, &'static str>, OwnershipCheckingError> = (|| {
            let site = txn.armed.site;
            let Some(Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            }) = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(site.rhs.expression())
                .ok()
                .map(|node| node.payload().clone())
            else {
                return Ok(Err("lost exact RHS"));
            };
            let frame = |state: &ValueState, active| {
                matches!(state.iterations.as_slice(), [frame]
                if frame.matches_completed_continue_frame(site.provider, site.provider_source, active))
            };
            if txn.break_prefix.is_some()
                || !frame(&zero, false)
                || !frame(&entered, true)
                || zero.closures.get(&site.holder) != Some(&site.initial.expression())
                || !site.roots.iter().all(|root| value(&zero, *root).is_some())
            {
                return Ok(Err("not the actual independent zero and guarded delivery"));
            }
            entered.replacements.push(site.holder);
            if !self.expression(
                condition,
                super::super::DropExpressionUse::Read,
                &mut entered,
            )? || self.checker.ordinary_condition_outcomes(condition) != (true, true)
            {
                return Ok(Err("not both actual normal Boolean arms"));
            }
            let mut then_state = entered.clone(); // the same genuine Boolean fork as owner_if_edges
            let usage = self.control_result_usage(site.rhs.expression());
            let mut arms = Vec::new();
            for (role, body, state) in [(0, then_branch, &mut then_state), (1, other, &mut entered)]
            {
                let rhs = site.rhs.expression();
                let row_start = self.facts.len();
                self.drop_branch_entry(rhs, role, &[], state);
                let (tail, evaluated) = self.evaluate_control_body(body, usage, state)?;
                let Some(tail) = tail.filter(|_| evaluated.continues) else {
                    return Ok(Err("no actual normally completing arm tail"));
                };
                let Some(closure) = self.closure_origin(tail, state)? else {
                    return Ok(Err("no actual concrete arm formation"));
                };
                let descriptor = site.captures[role];
                let selected = site.roots[role];
                let Some(root) = value(state, selected).cloned() else {
                    return Ok(Err("selected root disappeared before branch cleanup"));
                };
                if self.checker.unit_expression(closure) != descriptor.lambda()
                    || descriptor.source() != UnitClosureCaptureSource::Symbol(selected)
                    || descriptor.borrow_kind() != Some(LoanKind::Shared)
                    || self.closure_value_asap(closure, state)? != Some(true)
                    || value(&zero, selected) != Some(&root)
                    || state.closures.get(&site.holder) != Some(&site.initial.expression())
                    || state.replacements.as_slice() != [site.holder]
                    || !frame(state, true)
                {
                    return Ok(Err(
                        "wrong actual tail, root, replacement, or provider provenance",
                    ));
                }
                let start = self.iteration_actions.finite_cleanup_checkpoint();
                let previous = self.iteration_actions.len();
                self.drop_branch_exit_preserving(rhs, role, state, Some(selected));
                let stop = self.iteration_actions.finite_cleanup_checkpoint();
                let rows: Vec<_> = self.facts[row_start..].to_vec();
                let unselected = site.roots[1 - role];
                let legitimate_early_drop = matches!(rows.as_slice(), [] if value(state, unselected).is_some())
                    || matches!(rows.as_slice(), [row]
                        if row.point() == (PlannerDropPoint::BranchExit { control: rhs, branch: role })
                            && row.target() == super::super::PlannerDropTarget::Named(unselected)
                            && value(state, unselected).is_none());
                if value(state, selected) != Some(&root) || !legitimate_early_drop {
                    return Ok(Err("unexpected branch cleanup/selected Shared backing"));
                }
                let [drop] = rows.as_slice() else {
                    return Ok(Err("missing unique actual branch Drop"));
                };
                let Some((_, emitted)) = self.iteration_actions.newly_recorded_drop(
                    previous,
                    drop.point(),
                    drop.into_unit(site.rhs.source_unit()),
                ) else {
                    return Ok(Err("missing actual branch action handle"));
                };
                if !emitted.same_record(&start) {
                    return Ok(Err("branch drop did not start at its authored append cut"));
                }
                arms.push(BreakArm {
                    parent_drop: ParentBranchDrop {
                        fact_ordinal: row_start,
                        append: [start, stop],
                        emitted,
                    },
                    actions: None,
                    closure,
                    root,
                    state: std::mem::take(state),
                    rows,
                    commit: Vec::new(),
                    jump: Vec::new(),
                    terminal: Vec::new(),
                });
            }
            let Ok(mut arms): Result<[BreakArm; 2], _> = arms.try_into() else {
                return Ok(Err("missing alternate actual arm"));
            };
            let Some(jump) = txn.armed.jump else {
                return Ok(Err("missing qualified Break"));
            };
            for arm in &mut arms {
                if let Err(reason) = self.advance_selected_break_arm(site, jump, arm)? {
                    return Ok(Err(reason));
                }
            }
            let zero = match self.finish_selected_break_zero(site, zero)? {
                Ok(rows) => rows,
                Err(reason) => return Ok(Err(reason)),
            };
            Ok(Ok(BreakPrefix { zero, arms }))
        })(
        );
        txn.break_prefix = Some(result?);
        self.selected_loop = Some(txn);
        Ok(())
    }
}

impl DropPlanner<'_, '_> {
    fn advance_selected_break_arm(
        &mut self,
        site: Site,
        jump: ExpressionId,
        arm: &mut BreakArm,
    ) -> Result<Result<(), &'static str>, OwnershipCheckingError> {
        let assignment = site.assignment.expression();
        let Expression::Assignment {
            target,
            operator,
            value: rhs,
            ..
        } = *self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(assignment)?
            .payload()
        else {
            return Ok(Err("missing exact assignment"));
        };
        if operator != crate::parser::AssignmentOperator::Assign
            || rhs != site.rhs.expression()
            || !matches!(
                self.checker.parsed.ast().expressions().get(jump)?.payload(),
                Expression::Break { .. }
            )
            || arm.state.replacements.as_slice() != [site.holder]
            || arm.state.closures.get(&site.holder) != Some(&site.initial.expression())
            || value(&arm.state, arm.root.symbol) != Some(&arm.root)
        {
            return Ok(Err("invalid incoming actual replacement"));
        }
        arm.state.replacements.pop();
        // Each actual arm owns its state. Give its continuation a fresh action
        // sink so equal static Drop rows on different edges cannot deduplicate.
        // No Checker, RHS condition, arm expression, or provider is replayed.
        let mut lane = DropPlanner::with_indices(self.checker, self.liveness.share(), Some(self));
        lane.owner_observation_enabled = false;
        lane.scope_depth = self.scope_depth;
        lane.loop_boundaries
            .extend_from_slice(&self.loop_boundaries);
        lane.binding_depths.extend(
            arm.state
                .values
                .iter()
                .map(|owner| (owner.symbol, owner.scope_depth)),
        );
        let old = value(&arm.state, site.holder).ok_or("lost prior thin holder");
        let Ok(old) = old else {
            return Ok(Err("lost prior thin holder"));
        };
        let old_origin = old.origin;
        if !lane.commit_normal_assignment(
            assignment,
            target,
            operator,
            rhs,
            (Some(arm.closure), Some(true)),
            &mut arm.state,
        )? {
            return Ok(Err("assignment did not complete"));
        }
        let Some(installed) = value(&arm.state, site.holder).cloned() else {
            return Ok(Err("ordinary commit did not install holder"));
        };
        if installed.origin != site.assignment_origin
            || arm.state.closures.get(&site.holder) != Some(&arm.closure)
            || value(&arm.state, arm.root.symbol) != Some(&arm.root)
            || !matches!(lane.facts.as_slice(), [row]
                if row.point() == PlannerDropPoint::AfterExpression(rhs)
                    && row.target() == super::super::PlannerDropTarget::Named(site.holder)
                    && row.into_unit(site.rhs.source_unit()).value_origin() == old_origin)
        {
            return Ok(Err(
                "wrong old-thin retirement or installed selected holder",
            ));
        }
        arm.commit = lane.facts.clone();
        let start = lane.iteration_actions.break_checkpoint();
        if lane.owner_loop_jump_expression(jump, false, &mut arm.state)? {
            return Ok(Err("original Break returned a normal continuation"));
        }
        let jump_point = UnitDropPoint::ControlTransfer(self.checker.unit_expression(jump));
        arm.jump = lane
            .iteration_actions
            .break_cleanup_since(start)
            .map(|(point, action)| (point.into_unit(site.rhs.source_unit()), action.clone()))
            .collect();
        let expected = [
            (
                jump_point,
                Action::EndBinding {
                    statement: site.provider,
                    symbol: site.element,
                },
            ),
            (jump_point, Action::EndElement(site.provider)),
            (jump_point, Action::FinishProvider(site.provider)),
            (jump_point, Action::EndSource(site.provider)),
        ];
        if arm.jump != expected
            || lane.facts != arm.commit
            || !lane.resource_deferred.is_empty()
            || !arm.state.iterations.is_empty()
            || value(&arm.state, site.holder) != Some(&installed)
            || arm.state.closures.get(&site.holder) != Some(&arm.closure)
            || value(&arm.state, arm.root.symbol) != Some(&arm.root)
        {
            return Ok(Err("wrong actual named Break cleanup or post-jump custody"));
        }
        // The actual lexical continuation is outside the original loop; do
        // not re-enter the provider (or run the tail in the parent traversal).
        lane.loop_boundaries.pop();
        lane.scope_depth -= 1;
        let start = lane.iteration_actions.finite_cleanup_checkpoint();
        if !lane.statement(site.tail.statement(), &mut arm.state)? {
            return Ok(Err("selected original terminal did not complete"));
        }
        let end = lane.iteration_actions.finite_cleanup_checkpoint();
        let Some(rows) = lane
            .iteration_actions
            .exact_cleanup_cut::<3>([&start, &end], site.function.source_unit())
        else {
            return Ok(Err("wrong selected terminal action width"));
        };
        let returned = UnitDropPoint::CallReturn(site.terminal);
        if rows[0]
            != (
                returned,
                Action::EndCaptureLoan {
                    closure: self.checker.unit_expression(arm.closure),
                    source: UnitClosureCaptureSource::Symbol(arm.root.symbol),
                },
            )
            || !break_drop_matches(site, &rows[1], returned, site.holder, installed.origin)
            || !break_drop_matches(site, &rows[2], returned, arm.root.symbol, arm.root.origin)
            || !break_terminal_consumed(site, &lane, &arm.state)
        {
            return Ok(Err(
                "selected terminal changed custody or used the wrong cleanup order",
            ));
        }
        arm.terminal = Vec::from(rows);
        arm.actions = Some(lane.iteration_actions);
        Ok(Ok(()))
    }

    fn finish_selected_break_zero(
        &mut self,
        site: Site,
        mut zero: ValueState,
    ) -> Result<Result<ZeroBreakActions, &'static str>, OwnershipCheckingError> {
        let mut lane = DropPlanner::with_indices(self.checker, self.liveness.share(), Some(self));
        lane.scope_depth = self.scope_depth - 1;
        lane.owner_observation_enabled = false;
        lane.binding_depths.extend(
            zero.values
                .iter()
                .map(|owner| (owner.symbol, owner.scope_depth)),
        );
        let Some(thin) = value(&zero, site.holder).cloned() else {
            return Ok(Err("zero lost thin holder"));
        };
        if zero.closures.get(&site.holder) != Some(&site.initial.expression())
            || !matches!(zero.iterations.as_slice(), [frame]
                if frame.matches_completed_continue_frame(site.provider, site.provider_source, false))
        {
            return Ok(Err("invalid actual zero predecessor"));
        }
        let first = lane.iteration_actions.finite_cleanup_checkpoint();
        lane.finish_iteration(
            PlannerDropPoint::LoopExit(site.provider.statement()),
            crate::ownership_checking::UnitIterationExitKind::Exhaustion,
            &mut zero,
        );
        lane.drop_loop_exit(site.provider.statement(), &mut zero);
        if value(&zero, site.holder) != Some(&thin)
            || !lane.statement(site.tail.statement(), &mut zero)?
        {
            return Ok(Err("lost genuine zero thin terminal"));
        }
        let Some(rows) = lane
            .iteration_actions
            .exact_worker_cleanups::<5>(site.function.source_unit())
        else {
            return Ok(Err("wrong zero action width"));
        };
        let exit = UnitDropPoint::LoopExit(site.provider);
        let returned = UnitDropPoint::CallReturn(site.terminal);
        if rows[0] != (exit, Action::FinishProvider(site.provider))
            || rows[1] != (exit, Action::EndSource(site.provider))
            || !break_drop_matches(site, &rows[2], exit, site.roots[1], site.root_origins[1])
            || !break_drop_matches(site, &rows[3], exit, site.roots[0], site.root_origins[0])
            || !break_drop_matches(site, &rows[4], returned, site.holder, thin.origin)
            || !break_terminal_consumed(site, &lane, &zero)
        {
            return Ok(Err(
                "zero exit or thin terminal order does not match actual rows",
            ));
        }
        Ok(Ok((lane.iteration_actions, first, Vec::from(rows))))
    }
}

fn break_drop_matches(
    site: Site,
    row: &(UnitDropPoint, Action),
    point: UnitDropPoint,
    symbol: UnitSymbolId,
    origin: Span,
) -> bool {
    matches!(row, (at, Action::Drop(fact)) if *at == point && site.drop_matches(*fact, point, symbol, origin))
}

fn break_terminal_consumed(site: Site, lane: &DropPlanner<'_, '_>, state: &ValueState) -> bool {
    state.iterations.is_empty()
        && state.values.is_empty()
        && state.closures.is_empty()
        && state.closure_asap.is_empty()
        && state.this.is_none()
        && state.replacements.is_empty()
        && state.borrow_bindings.is_empty()
        && state.pending_borrow_results.is_empty()
        && state.pending_loans.is_empty()
        && state.pending_borrows.is_empty()
        && state.pending_capture_borrows.is_empty()
        && state.pending_temporaries.is_empty()
        && state.borrow_call_transports.is_empty()
        && state.borrow_binding_transports.is_empty()
        && state.borrow_forward_transports.is_empty()
        && lane.resource_deferred.is_empty()
        && [site.holder, site.roots[0], site.roots[1]]
            .into_iter()
            .all(|symbol| value(state, symbol).is_none() && !state.closures.contains_key(&symbol))
}

mod break_root;
pub(in super::super) use break_root::IsolatedBreakRoot;
mod break_receipt;
pub(in super::super::super) use break_receipt::ScopedBreakReceipt;

pub(in super::super::super) fn plan_conditional_break(
    checker: &Checker<'_>,
    ready: Ready,
) -> Result<break_receipt::IsolatedCheck, String> {
    if ready.armed.jump.is_none()
        || !Arc::ptr_eq(checker.typed.analysis_owner(), &ready.owner)
        || !checker.typed.has_valid_type_facts()
        || !checker.checker_deferred.is_empty()
    {
        return Err("invalid scoped typed owner or deferred Checker".into());
    }
    let liveness = liveness::build(checker, true).map_err(|error| format!("{error:?}"))?;
    if !liveness.deferred.is_empty() {
        return Err("deferred liveness".into());
    }
    let mut planner = DropPlanner::new(checker, liveness);
    planner.selected_loop = Some(Box::new(Transaction::new(ready.armed)));
    planner.iteration_actions.enabled = true;
    let mut planner = planner.run().map_err(|error| format!("{error:?}"))?;
    if !planner.resource_deferred.is_empty() {
        return Err("deferred residual Planner".into());
    }
    let isolated = planner
        .isolated_conditional_break
        .take()
        .ok_or("missing isolated actual root")?
        .0?;
    let jump = checker.unit_expression(isolated.txn.armed.jump.ok_or("missing exact jump")?);
    let scoped = ScopedBreakReceipt::seal(
        isolated.txn.armed.site,
        break_receipt::BreakAuthority {
            jump,
            owner: ready.owner,
        },
        isolated
            .txn
            .break_prefix
            .ok_or("missing actual analyzed provider")??,
        isolated.actions,
        isolated.facts,
        isolated.scope,
        isolated.template,
    )
    .ok_or("incomplete or mismatched affine Break rows")?;
    scoped.with_finalized_actual_residual(planner)
}
