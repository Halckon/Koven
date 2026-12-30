//! Private evidence at a checked two-edge resource join; never a cleanup plan.
//! Production preparation only; never an execution capability until consumed.

mod continuation;
use continuation::arm_expression;
mod sites;
use sites::sites;
mod early_exit;
mod exit_order;
use early_exit::{EarlySite, OutputSite, early_exit};
#[cfg(any(test, feature = "e2-two-source-test-support"))]
pub(super) mod factory;
pub(super) mod fresh_loop;
mod guarded;
#[cfg(test)]
pub(super) use guarded::triple_probe;
mod multi;
mod observation;
mod peer_exit;
use observation::MemberObservationSite;
pub(super) mod receiver_move;
use receiver_move::observe_normal_resource_receiver_move;
mod reinit;
use reinit::{PartialResourceReinitEdge, observe_partial_reinit_edge};

use super::{
    Checker, OwnedValue, OwnershipDeferredReason, PlannerDropFact, PlannerDropPoint,
    PlannerDropTarget, UnitExpressionId, UnitOwnershipDeferredFact, UnitSymbolId, ValueState,
    loan_region::AdmissionIndex,
};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::DeclarationId,
    ownership_checking::{UnitCallArgumentOwnershipKind, UnitValueDeliveryKind},
    parser::{Expression, Statement},
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitCallableTarget},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NormalResourceMove {
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) target: UnitCallableTarget,
    pub(super) root: UnitSymbolId,
}

// The type descriptor alone cannot prove that the argument completed or that
// the chosen call returned normally. The checked delivery alone cannot prove
// which typed call/ABI completed. Require both producers.
pub(super) fn observe_normal_resource_move(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    root: UnitSymbolId,
) -> Option<NormalResourceMove> {
    observe_normal_resource_move_with_rows(checker, call, root, checker.value_deliveries.as_slice())
}

fn observe_normal_resource_move_with_rows(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    root: UnitSymbolId,
    rows: &[crate::ownership_checking::UnitValueDeliveryFact],
) -> Option<NormalResourceMove> {
    if !checker.diagnostics.is_empty()
        || call.source_unit() != checker.source_unit
        || root.source_unit() != checker.source_unit
        || checker.call_dispatch.get(&call) != Some(&true)
        || !checker.entered_calls.contains(&call)
    {
        return None;
    }
    let typed = checker.typed;
    let descriptor = typed.call(call)?;
    let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
        return None;
    };
    let [parameter] = descriptor.arguments() else {
        return None;
    };
    let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
        return None;
    };
    let argument = contract.argument();
    if descriptor.expression() != call
        || descriptor.receiver().is_some()
        || descriptor.aborts()
        || Some(descriptor.return_type()) != typed.types().builtin(BuiltinType::Unit)
        || parameter.argument_index() != 0
        || parameter.parameter_index() != 0
        || parameter.mode() != ParameterMode::Value
        || parameter.parameter_type() != contract.parameter_type()
        || Some(contract.parameter_type()) != typed.symbol_type(root)
        || typed.is_resource_type(contract.parameter_type()) != Some(true)
        || contract.call() != call
        || contract.parameter_index() != 0
        || contract.kind() != UnitCallArgumentOwnershipKind::Value
        || contract.crosses_thread()
        || argument.source_unit() != checker.source_unit
        || !checker.completed_arguments.contains(&argument)
    {
        return None;
    }
    let mut deliveries = rows
        .iter()
        .filter(|row| row.call() == call && row.argument() == argument);
    let delivery = deliveries.next()?;
    if deliveries.next().is_some()
        || delivery.kind() != UnitValueDeliveryKind::Move
        || !delivery
            .place()
            .is_some_and(|place| place.is_root() && place.root() == root)
    {
        return None;
    }
    Some(NormalResourceMove {
        call,
        argument,
        target: UnitCallableTarget::Declaration(declaration),
        root,
    })
}

impl NormalResourceMove {
    fn free_declaration(self) -> Option<DeclarationId> {
        match self.target {
            UnitCallableTarget::Declaration(declaration) => Some(declaration),
            UnitCallableTarget::Symbol(_) => None,
        }
    }
}

/// Closed ordinary if edges with one missing root. Exact generations of all
/// remaining roots and their relative order are preserved as planner values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct PartialResourceEdges {
    pub(super) control: UnitExpressionId,
    pub(super) transferred: NormalResourceMove,
    pub(super) absent_arm: usize,
    pub(super) retained: OwnedValue,
    /// Offset in the real pre-split lexical ownership sequence, not symbol order.
    pub(super) original_rank: usize,
    unaffected: Vec<OwnedValue>,
    reinit: Option<PartialResourceReinitEdge>,
    additional: Option<multi::AdditionalEdge>,
}

pub(super) fn settled(state: &ValueState) -> bool {
    state.pending_loans.is_empty()
        && state.pending_temporaries.is_empty()
        && state.pending_borrows.is_empty()
        && state.pending_capture_borrows.is_empty()
        && state.borrow_bindings.is_empty()
        && state.pending_borrow_results.is_empty()
        && state.replacements.is_empty()
        && state.closures.is_empty()
        && state.iterations.is_empty()
        && state.this.is_none()
}

fn partial_edges(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    (arms, incoming, continuations): ([StatementId; 2], &ValueState, &[ValueState]),
    call: UnitExpressionId,
    root: UnitSymbolId,
    reinit: Option<PartialResourceReinitEdge>,
) -> Option<PartialResourceEdges> {
    partial_edges_with_implicit(
        checker,
        control,
        (arms.map(Some), incoming, continuations),
        call,
        root,
        reinit,
        (None, None),
    )
}

fn partial_edges_with_implicit(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    (arms, incoming, continuations): ([Option<StatementId>; 2], &ValueState, &[ValueState]),
    call: UnitExpressionId,
    root: UnitSymbolId,
    reinit: Option<PartialResourceReinitEdge>,
    (receiver_index, propagation): (Option<&OnceCell<AdmissionIndex>>, Option<UnitExpressionId>),
) -> Option<PartialResourceEdges> {
    let [then, otherwise] = continuations else {
        return None;
    };
    if control.source_unit() != checker.source_unit {
        return None;
    }
    // Neither the retained nor the missing owner may be backed by an
    // unfinished transport, a live borrow/capture, or a replacement in flight.
    if ![incoming, then, otherwise].into_iter().all(settled) {
        return None;
    }
    let transferred = if propagation.is_some() {
        observe_normal_resource_receiver_move(checker, receiver_index?, call, root, propagation)?
    } else {
        observe_normal_resource_move(checker, call, root).or_else(|| {
            observe_normal_resource_receiver_move(checker, receiver_index?, call, root, None)
        })?
    };
    let mut roots = incoming
        .values
        .iter()
        .enumerate()
        .filter(|(_, value)| value.symbol == root);
    let (original_rank, original) = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    let absent_arm = match (
        then.position(root).is_none(),
        otherwise.position(root).is_none(),
    ) {
        (true, false) => 0,
        (false, true) => 1,
        _ => return None,
    };
    if reinit.is_none()
        && !continuation::matches_transfer(
            checker,
            arms[absent_arm]?,
            propagation.unwrap_or(transferred.call),
            propagation.is_some(),
        )
    {
        return None;
    }
    let missing = &continuations[absent_arm].values;
    let present = &continuations[1 - absent_arm].values;
    if present != &incoming.values
        || !missing
            .iter()
            .eq(incoming.values.iter().filter(|value| value.symbol != root))
    {
        return None;
    }
    Some(PartialResourceEdges {
        control,
        transferred,
        absent_arm,
        retained: original.clone(),
        original_rank,
        unaffected: missing.clone(),
        reinit,
        additional: None,
    })
}

mod output;
pub(super) use output::{completed_output_operand, static_output};

fn sole_common_exit(
    checker: &Checker<'_>,
    join: UnitExpressionId,
    returned: UnitExpressionId,
) -> Option<(StatementId, ExpressionId, ExpressionId)> {
    let ast = checker.parsed.ast();
    let Ok(returned_node) = ast.expressions().get(returned.expression()) else {
        return None;
    };
    if join.source_unit() != checker.source_unit
        || returned.source_unit() != checker.source_unit
        || !matches!(
            returned_node.payload(),
            Expression::Return { value: None, .. }
        )
    {
        return None;
    }
    let statement_expression = |statement| {
        let node = ast.statements().get(statement).ok()?;
        let Statement::Expression { expression } = node.payload() else {
            return None;
        };
        Some(*expression)
    };
    let mut scopes = ast.statements().iter().filter_map(|(_, node)| {
        let Statement::Block { elements } = node.payload() else {
            return None;
        };
        match elements.as_slice() {
            [.., split, neutral, exit]
                if statement_expression(*split) == Some(join.expression())
                    && statement_expression(*exit) == Some(returned.expression()) =>
            {
                let expression = statement_expression(*neutral)?;
                Some((*neutral, expression, static_output(checker, expression)?))
            }
            _ => None,
        }
    });
    let site = scopes.next()?;
    scopes.next().is_none().then_some(site)
}

use crate::{
    parser::{FunctionBody, FunctionForm, Item},
    type_checking::UnitItemId,
};
use std::{cell::OnceCell, collections::BTreeMap};

#[derive(Clone, Copy)]
struct ResultSite {
    propagation: UnitExpressionId,
    derived: Option<ResultRootSite>,
    second: Option<ResultRootSite>,
    third: Option<(UnitSymbolId, MemberObservationSite)>,
    next_close: Option<UnitExpressionId>,
    late_peers: Option<[UnitExpressionId; 2]>,
    suffix: Option<observation::suffix_receipt::Site>,
    call: UnitExpressionId,
    output: Option<OutputSite>,
    observation: Option<UnitExpressionId>,
    member_observation: Option<MemberObservationSite>,
    tail_output: Option<UnitExpressionId>,
    comparison_tail: bool,
}

#[derive(Clone, Copy)]
enum ResultRootCarrier {
    Named(UnitSymbolId),
    DirectTemporary,
}

#[derive(Clone, Copy)]
struct ResultRootSite {
    companion: bool,
    carrier: ResultRootCarrier,
    root: UnitSymbolId,
    factory: UnitExpressionId,
    argument: UnitExpressionId,
    acquisition: UnitExpressionId,
    return_carrier: crate::type_checking::UnitTypeId,
}

#[derive(Clone, Copy)]
struct Site {
    #[cfg(any(test, feature = "e2-two-source-test-support"))]
    staged_factory: Option<factory::FactorySite>,
    callable: UnitItemId,
    returned: UnitExpressionId,
    parameter_count: usize,
    early: Option<EarlySite>,
    multiple: bool,
    sequential: Option<[UnitExpressionId; 2]>,
    result: Option<ResultSite>,
}

#[derive(Clone, Debug)]
struct ReinitWatch {
    outer: UnitExpressionId,
    inner: UnitExpressionId,
    original: OwnedValue,
    moving_arm: usize,
    moved_call: UnitExpressionId,
    inner_edge: Option<PartialResourceReinitEdge>,
}

fn two_arm_statements(
    checker: &Checker<'_>,
    statement: StatementId,
) -> Option<[UnitExpressionId; 2]> {
    let ast = checker.parsed.ast().statements();
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        ast.get(statement).ok()?.payload()
    else {
        return None;
    };
    let [first, second] = elements.as_slice() else {
        return None;
    };
    let expression = |statement| {
        let Statement::Expression { expression } = ast.get(statement).ok()?.payload() else {
            return None;
        };
        Some(checker.unit_expression(*expression))
    };
    Some([expression(*first)?, expression(*second)?])
}

#[derive(Default)]
pub(super) struct Preparation {
    pub(super) when_join: Option<Box<super::when_resource::Candidate>>,
    pub(super) when_arm: Option<super::control::WhenArm>,
    sites: Option<BTreeMap<UnitExpressionId, Site>>,
    pub(super) fresh_loop: Option<Box<fresh_loop::Watch>>,
    #[cfg(test)]
    pub(super) outer_probe: Option<Box<fresh_loop::outer_observation::Probe>>,
    pub(super) mixed_loop_plans: Option<
        Vec<(
            UnitOwnershipDeferredFact,
            crate::ownership_checking::MixedLoopPlan,
        )>,
    >,
    pub(super) loop_receipts:
        BTreeMap<UnitExpressionId, crate::ownership_checking::PreparedLoopResource>,
    pending: Option<ReturnCandidate>,
    guarded_watch: Option<Box<guarded::Watch>>,
    guarded_pending: Option<Box<guarded::Watch>>,
    guarded_indexed: bool,
    guarded_third_pending: Option<Box<guarded::triple_probe::Watch>>,
    guarded_third_watch: Option<Box<guarded::triple_probe::Watch>>,
    late_peer_rows: [Option<peer_exit::PeerExit>; 2],
    suffix_binding: Option<ValueState>,
    suffix_finished: Option<observation::suffix_receipt::ObservedSuffix>,
    observations: BTreeMap<UnitExpressionId, Option<OwnedValue>>,
    member_returns: BTreeMap<UnitExpressionId, Option<observation::MemberReturn>>,
    member_error_exits: BTreeMap<UnitExpressionId, Option<observation::MemberErrorExit>>,
    reinit: Option<Box<ReinitWatch>>,
    completed: BTreeMap<UnitExpressionId, super::super::super::PreparedPartialResource>,
}

pub(super) struct ReturnCandidate {
    site: Site,
    edge: PartialResourceEdges,
    frontier: usize,
    early_drop: Option<PlannerDropFact>,
    propagation_drops: Vec<PlannerDropFact>,
}

impl Preparation {
    pub(super) fn begin_if(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        arms: [StatementId; 2],
        state: &ValueState,
    ) {
        if self.reinit.is_some() || checker.constant_control || !checker.diagnostics.is_empty() {
            return;
        }
        let [original, _] = state.values.as_slice() else {
            return;
        };
        if checker
            .typed
            .symbol_type(original.symbol)
            .is_none_or(|ty| checker.typed.is_resource_type(ty) != Some(true))
        {
            return;
        }
        let Some((moving_arm, [call, inner])) = arms
            .into_iter()
            .enumerate()
            .find_map(|(arm, statement)| Some((arm, two_arm_statements(checker, statement)?)))
        else {
            return;
        };
        let control = checker.unit_expression(id);
        let site = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .get(&control);
        let Some(site) = site.filter(|site| {
            matches!(
                (site.parameter_count, site.early.is_some()),
                (2, false) | (3, true)
            )
        }) else {
            return;
        };
        let ast = checker.parsed.ast().expressions();
        let Some(Expression::If {
            condition,
            else_branch: Some(_),
            ..
        }) = ast.get(inner.expression()).ok().map(|node| node.payload())
        else {
            return;
        };
        let Some(Expression::If {
            condition: outer_condition,
            ..
        }) = ast.get(id).ok().map(|node| node.payload())
        else {
            return;
        };
        let same_type = checker.typed.types().builtin(BuiltinType::Boolean);
        let place = |expression| {
            checker
                .place(expression)
                .ok()
                .flatten()
                .filter(|place| place.is_root())
        };
        if checker
            .typed
            .expression_type(checker.unit_expression(*condition))
            != same_type
            || !matches!(
                ast.get(*condition).ok().map(|node| node.payload()),
                Some(Expression::Name)
            )
            || !matches!((place(*outer_condition), place(*condition)),
                (Some(outer), Some(inner)) if outer.root() != inner.root())
            || arm_expression(checker, arms[1 - moving_arm])
                .is_none_or(|expression| static_output(checker, expression.expression()).is_none())
            || observe_normal_resource_move(checker, call, original.symbol).is_none()
        {
            return;
        }
        if let Some(early) = site.early {
            // The three-way resource choice and the later exit dispatch must
            // retain independent, distinctly bound Bool selectors.
            let (Some(outer), Some(inner)) = (place(*outer_condition), place(*condition)) else {
                return;
            };
            let formal = |symbol| {
                checker.symbol_kind(symbol)
                    == Some(crate::name_resolution::SymbolKind::ValueParameter)
            };
            if early.condition == inner.root()
                || ![outer.root(), inner.root(), early.condition]
                    .into_iter()
                    .all(formal)
            {
                return;
            }
        }
        self.reinit = Some(Box::new(ReinitWatch {
            outer: control,
            inner,
            original: original.clone(),
            moving_arm,
            moved_call: call,
            inner_edge: None,
        }));
    }

    pub(super) fn discard_unsealed_if(&mut self, control: UnitExpressionId) {
        if self
            .reinit
            .as_ref()
            .is_some_and(|watch| watch.outer == control)
        {
            self.reinit = None;
        }
    }

    pub(super) fn observe_if(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        arms: [Option<StatementId>; 2],
        incoming: &ValueState,
        states: &[ValueState],
        (facts_written, branch_facts, receiver_index): (
            usize,
            &[PlannerDropFact],
            &OnceCell<AdmissionIndex>,
        ),
    ) {
        let [then, otherwise] = states else { return };
        let control = checker.unit_expression(id);
        let explicit = match arms {
            [Some(then), Some(otherwise)] => Some([then, otherwise]),
            [Some(_), None] if matches!(incoming.values.len(), 1..=3) => None,
            _ => return,
        };
        #[cfg(test)]
        if let (Some(arms), Some(probe)) = (explicit, self.outer_probe.as_mut()) {
            probe.split(checker, control, arms, incoming, states);
        }
        if let Some(arms) = explicit
            && let Some(watch) = self
                .fresh_loop
                .as_mut()
                .filter(|watch| watch.control == control)
        {
            watch.observe_split(checker, arms, incoming, states);
        }
        if let Some(arms) = explicit
            && let Some(watch) = self.reinit.as_mut().filter(|watch| watch.inner == control)
        {
            watch.inner_edge = observe_partial_reinit_edge(
                checker,
                control,
                arms,
                incoming,
                states,
                &watch.original,
            );
            return;
        }
        let reinit = if explicit.is_some()
            && self
                .reinit
                .as_ref()
                .is_some_and(|watch| watch.outer == control)
        {
            self.reinit.take()
        } else {
            None
        };
        if let Some(arms) = explicit
            && let Some(site) = self
                .sites
                .get_or_insert_with(|| sites(checker))
                .get(&control)
                .copied()
            && site.result.is_none()
            && let Some([first, second]) = site.sequential
        {
            self.observe_sequential_columns(
                checker,
                control,
                [first, second],
                site,
                (arms, incoming, states),
                facts_written,
            );
            return;
        }
        let Some(earlier) = incoming.values.first() else {
            return;
        };
        if !matches!(incoming.values.len(), 1..=5) {
            return;
        }
        let candidate = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .get(&control)
            .copied();
        if incoming.values.len() >= 4
            && (explicit.is_none()
                || candidate.is_none_or(|site| {
                    !site.multiple
                        || site.result.is_some()
                        || site.sequential.is_some()
                        || site.early.is_some()
                }))
        {
            return;
        }
        if let Some(site) = candidate
            && let Some([_, second]) = site.sequential
            && control == second
            && site.result.is_some()
        {
            self.observe_second_close(
                checker,
                control,
                (arms, incoming, states),
                (facts_written, branch_facts, receiver_index),
            );
            return;
        }
        let result = candidate.and_then(|site| site.result);
        let root = if let Some((root, member)) = result.and_then(|site| site.third) {
            let [a, b, c] = incoming.values.as_slice() else {
                return;
            };
            let Some((first, second)) = result.and_then(|site| site.derived.zip(site.second))
            else {
                return;
            };
            let conditional = if result.is_some_and(|site| site.late_peers.is_some()) {
                a.symbol
            } else if candidate.is_some_and(|site| site.sequential.is_some()) {
                b.symbol
            } else {
                root
            };
            if a.symbol != first.root
                || b.symbol != second.root
                || c.symbol != root
                || then.position(conditional).is_some()
                || !checker.entered_calls.contains(&second.factory)
                || checker.call_dispatch.get(&second.factory) != Some(&true)
                || !checker.completed_arguments.contains(&second.argument)
                || !checker.entered_calls.contains(&member.call)
            {
                return;
            }
            conditional
        } else if let Some(second) = result.and_then(|site| site.second) {
            let [first, actual] = incoming.values.as_slice() else {
                return;
            };
            if actual.symbol != second.root
                || first.origin == actual.origin
                || !checker.entered_calls.contains(&second.factory)
                || checker.call_dispatch.get(&second.factory) != Some(&true)
                || !checker.completed_arguments.contains(&second.argument)
            {
                return;
            }
            actual.symbol
        } else {
            earlier.symbol
        };
        let absent = match (
            then.position(root).is_none(),
            otherwise.position(root).is_none(),
        ) {
            (true, false) => 0,
            (false, true) => 1,
            _ => return,
        };
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return;
        }
        let Some(site) = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .remove(&control)
        else {
            return;
        };
        if explicit.is_none()
            && (absent != 0
                || !site.result.is_some_and(|result| {
                    result.observation.is_none()
                        && result.derived.is_some_and(|root| root.companion)
                }))
        {
            return;
        }
        self.suffix_binding = None;
        self.suffix_finished = None;
        if self.pending.take().is_some() {
            return;
        }
        if site.multiple {
            let Some(arms) = explicit else { return };
            if reinit.is_some() || site.early.is_some() {
                return;
            }
            let Some(edge) = multi::paired_columns(checker, control, arms, incoming, states) else {
                return;
            };
            #[cfg(any(test, feature = "e2-two-source-test-support"))]
            if let Some(factory) = site.staged_factory
                && !factory.authenticates_pair(checker, incoming, &edge)
            {
                return;
            }
            self.pending = Some(ReturnCandidate {
                site,
                edge,
                frontier: facts_written,
                early_drop: None,
                propagation_drops: Vec::new(),
            });
            return;
        }
        let (call, inner) = if let Some(result) = site.result {
            if !matches!(incoming.values.len(), 1..=3)
                || reinit.is_some()
                || result.comparison_tail && result.second.is_none_or(|second| second.root != root)
                || !arms[absent].is_some_and(|arm| {
                    continuation::matches_transfer(
                        checker,
                        arm,
                        result.propagation,
                        result.output.is_none(),
                    )
                })
                || result.derived.is_some_and(|derived| {
                    // Successful propagation installs exactly the payload binding;
                    // the original carrier is no longer live. The acquisition Err
                    // already exits through ordinary Result cleanup, before this split.
                    incoming.values.len()
                        != 1 + usize::from(result.second.is_some())
                            + usize::from(result.third.is_some())
                        || earlier.symbol != derived.root
                        || matches!(derived.carrier, ResultRootCarrier::Named(carrier)
                            if incoming.position(carrier).is_some())
                        || !checker.entered_calls.contains(&derived.factory)
                        || checker.call_dispatch.get(&derived.factory) != Some(&true)
                        || !checker.completed_arguments.contains(&derived.argument)
                        || checker
                            .typed
                            .result_propagation(derived.acquisition)
                            .is_none()
                })
                || result.observation.is_some_and(|call| {
                    incoming.values.len() != 1
                        || self.observations.get(&call).and_then(Option::as_ref) != Some(earlier)
                })
                || self.refuses_member_observation(result.member_observation, earlier)
            {
                return;
            }
            (result.call, None)
        } else if incoming.values.len() != 2 {
            return;
        } else if let Some(watch) = reinit {
            let Some(inner) = watch.inner_edge else {
                return;
            };
            if !matches!(
                (site.parameter_count, site.early.is_some()),
                (2, false) | (3, true)
            ) || watch.original != *earlier
                || watch.moving_arm != absent
            {
                return;
            }
            (watch.moved_call, Some(inner))
        } else {
            if !matches!(
                (site.parameter_count, site.early.is_some()),
                (1, false) | (2, true)
            ) {
                return;
            }
            let Some(call) = arms[absent].and_then(|arm| arm_expression(checker, arm)) else {
                return;
            };
            (call, None)
        };
        let allow_receiver = inner.is_none() && site.early.is_none();
        let Some(edge) = partial_edges_with_implicit(
            checker,
            control,
            (arms, incoming, states),
            call,
            root,
            inner,
            (
                allow_receiver.then_some(receiver_index),
                site.result.map(|row| row.propagation),
            ),
        ) else {
            return;
        };
        let propagation_drops = if let Some(result) = site.result {
            let point = PlannerDropPoint::ControlTransfer(result.propagation.expression());
            let observed = branch_facts
                .iter()
                .copied()
                .filter(|row| row.point() == point)
                .collect::<Vec<_>>();
            if edge.unaffected.len() > 1 + usize::from(result.third.is_some())
                || !exit_order::matches_ordinary_rows(
                    point,
                    &edge.unaffected,
                    observed.iter().copied(),
                )
            {
                return;
            }
            observed
        } else {
            Vec::new()
        };
        if site.result.is_some_and(|row| row.late_peers.is_some()) {
            self.late_peer_rows = [None, None];
        }
        self.pending = Some(ReturnCandidate {
            site,
            edge,
            frontier: facts_written,
            early_drop: None,
            propagation_drops,
        });
    }

    pub(super) fn into_receipts(
        self,
    ) -> BTreeMap<UnitExpressionId, super::super::super::PreparedPartialResource> {
        self.completed
    }
}
