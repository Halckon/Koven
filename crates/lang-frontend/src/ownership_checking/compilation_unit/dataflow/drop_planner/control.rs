//! Control expression 分支 tail 的 usage 与析构规划。

use std::collections::BTreeSet;

use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::OwnershipCheckingError,
    parser::{Statement, WhenCondition, WhenEntry},
    type_checking::{NominalKind, UnitTypeKind},
};

use super::owner_transport::EvaluatedOwner;

use super::{
    DropExpressionUse, DropPlanner, OwnedValue, PlannerDropFact, PlannerDropPoint,
    PlannerDropTarget, ValueState, partial_resource::settled,
};

/// Ephemeral observation of one explicit body, not a second owner ledger.
/// A missing symbol alone could also be caused by a nested intersection.
pub(super) struct WhenArm {
    symbol: UnitSymbolId,
    entry: usize,
    take: Option<(ExpressionId, OwnedValue)>,
    // A function-tail Result test must preserve all earlier owner generations
    // through nested joins, before value-state compression.
    tail_prior_len: usize,
    invalid: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Custody {
    Retained,
    Consumed(ExpressionId),
}

struct WhenEdge {
    entry: usize,
    custody: Custody,
}

mod tail_result;

impl WhenArm {
    fn exact(current: &OwnedValue, incoming: &OwnedValue) -> bool {
        current.indexed_generation.is_none()
            && incoming.indexed_generation.is_none()
            && current == incoming
    }

    fn begin(entry: usize, incoming: &OwnedValue, state: &ValueState) -> Self {
        let symbol = incoming.symbol;
        Self {
            symbol,
            entry,
            take: None,
            tail_prior_len: 0,
            invalid: state
                .position(symbol)
                .is_none_or(|i| !Self::exact(&state.values[i], incoming)),
        }
    }

    pub(super) fn observe_take(
        &mut self,
        expression: ExpressionId,
        symbol: UnitSymbolId,
        value: Option<&OwnedValue>,
    ) {
        if symbol == self.symbol {
            self.invalid |= self.take.is_some() || value.is_none();
            self.take = value.cloned().map(|value| (expression, value));
        }
    }

    pub(super) fn observe_join(&mut self, states: &[ValueState]) {
        if states.len() > 1 {
            if self.tail_prior_len != 0 {
                let Some(prefix) = states[0].values.get(..self.tail_prior_len) else {
                    self.invalid = true;
                    return;
                };
                self.invalid |= states[1..].iter().any(|edge| {
                    edge.values.get(..self.tail_prior_len).is_none_or(|prior| {
                        !prior.iter().zip(prefix).all(|(a, b)| Self::exact(a, b))
                    })
                });
            }
            let first = states[0].position(self.symbol).is_some();
            self.invalid |= states[1..]
                .iter()
                .any(|edge| edge.position(self.symbol).is_some() != first);
        }
    }

    fn finish(self, incoming: &OwnedValue, state: &ValueState) -> Option<WhenEdge> {
        if self.invalid || !settled(state) {
            return None;
        }
        let custody = match (self.take.as_ref(), state.position(self.symbol)) {
            (Some((id, taken)), None) if Self::exact(taken, incoming) => Custody::Consumed(*id),
            (None, Some(i)) if Self::exact(&state.values[i], incoming) => Custody::Retained,
            _ => return None,
        };
        Some(WhenEdge {
            entry: self.entry,
            custody,
        })
    }
}

impl DropPlanner<'_, '_> {
    /// 与所有权检查的 `elvis_fallback_use` 一致：MoveOnly 右侧移交，其余只读取。
    pub(super) fn elvis_fallback_use(&self, elvis: ExpressionId) -> DropExpressionUse {
        if self.checker.elvis_fallback_moves(elvis) {
            DropExpressionUse::Consume
        } else {
            DropExpressionUse::Read
        }
    }

    pub(super) fn plan_elvis(
        &mut self,
        id: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        selection: super::super::elvis::ElvisSelection,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        use super::super::elvis::ElvisSelection;
        if matches!(selection, ElvisSelection::OnlyNullClosure) {
            // No alternate owner exists; do not insert an artificial branch
            // cleanup before the fallback environment reaches its binding.
            return Ok(self.expression(left, DropExpressionUse::Read, state)?
                && self.expression(right, DropExpressionUse::Consume, state)?);
        }
        // Guide 10 enum payload 消费：收窄 case 的单层 MoveOnly 载荷整体取走 subject，
        // 左侧求值即完成取走；两条后继都不再持有 subject，没有部分移动的合流。
        let case_payload = matches!(selection, ElvisSelection::BorrowedProjection)
            && self.checker.elvis_consumes_case_payload(left)?;
        if matches!(selection, ElvisSelection::BorrowedProjection) && !case_payload {
            // Recovery must never publish an owned projected Elvis transfer.
            self.defer_resource(id);
        }
        let moves = matches!(selection, ElvisSelection::Move { .. }) || case_payload;
        let temporary_move = match selection {
            ElvisSelection::MoveFromTemporary { owner } => Some(owner),
            _ => None,
        };
        let backing_owner = match selection {
            ElvisSelection::CopyFromTemporary { owner } => Some(owner),
            _ => None,
        };
        let left_use = if case_payload {
            DropExpressionUse::Consume
        } else if moves || backing_owner.is_some() {
            DropExpressionUse::Place
        } else {
            DropExpressionUse::Read
        };
        if !self.expression(left, left_use, state)? {
            return Ok(false);
        }
        if let Some(owner) = backing_owner {
            let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
            self.register_pending_temporary(id, owner, origin, false, state)?;
        }
        let mut continuing = Vec::new();
        if selection.may_skip_rhs() {
            let mut non_null = state.clone();
            if let ElvisSelection::Move { expression, symbol } = selection {
                self.take_named(expression, symbol, &mut non_null);
            }
            if backing_owner.is_some() {
                self.finish_pending_temporaries(
                    id,
                    PlannerDropPoint::BranchExit {
                        control: id,
                        branch: 0,
                    },
                    &mut non_null,
                );
            }
            self.drop_branch_exit(id, 0, &mut non_null);
            continuing.push(non_null);
        }
        if let Some(owner) = temporary_move {
            // The non-null successor transfers the evaluated result. Only the null
            // successor retains its wrapper while evaluating the diverging fallback.
            let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
            self.register_pending_temporary(id, owner, origin, false, state)?;
        }
        let right_use = if moves || temporary_move.is_some() {
            DropExpressionUse::Consume
        } else {
            DropExpressionUse::Read
        };
        if self.expression(right, right_use, state)? {
            if backing_owner.is_some() || temporary_move.is_some() {
                self.finish_pending_temporaries(
                    id,
                    PlannerDropPoint::BranchExit {
                        control: id,
                        branch: 1,
                    },
                    state,
                );
            }
            self.drop_branch_exit(id, 1, state);
            if let [present] = continuing.as_mut_slice() {
                self.settle_returned_fallback(id, present, state);
            }
            continuing.push(std::mem::take(state));
        }
        let falls_through = !continuing.is_empty();
        let selected = match selection {
            ElvisSelection::Move { symbol, .. } => Some(symbol),
            _ => None,
        };
        *state = self.merge_elvis_states(id, selected, continuing);
        Ok(falls_through)
    }

    /// Execute the release selected by the loan checker against concrete planner owners.
    pub(super) fn drop_branch_entry(
        &mut self,
        control: ExpressionId,
        branch: usize,
        settled: &[UnitSymbolId],
        state: &mut ValueState,
    ) {
        let Some(required) = self
            .checker
            .branch_capture_releases
            .get(&(self.checker.unit_expression(control), branch))
        else {
            return;
        };
        if required.values().any(|origins| origins.len() != 1) {
            self.defer_resource(control);
            return;
        }
        let point = PlannerDropPoint::BranchEntry { control, branch };
        let first_fact = self.facts.len();
        let candidates = state
            .values
            .iter()
            .rev()
            .filter(|value| required.contains_key(&value.symbol))
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        if candidates
            .iter()
            .any(|&symbol| !self.branch_release_matches(control, branch, symbol, state))
        {
            self.defer_resource(control);
            return;
        }
        for symbol in candidates {
            self.drop_named_asap(point, symbol, state);
        }
        let released = self.facts[first_fact..]
            .iter()
            .filter_map(|fact| match (fact.point(), fact.target()) {
                (emitted, PlannerDropTarget::Named(symbol)) if emitted == point => Some(symbol),
                _ => None,
            })
            .chain(settled.iter().copied())
            .collect::<BTreeSet<_>>();
        // A current owner still needs its exact BranchEntry row. An absent
        // owner is settled only by a matching retirement on every predecessor,
        // not just because the current planner state has no value.
        if required.iter().any(|(symbol, origins)| {
            if released.contains(symbol) {
                return false;
            }
            let settled_earlier = state.position(*symbol).is_none()
                && !state.closures.contains_key(symbol)
                && state
                    .shared_retirement(*symbol)
                    .is_some_and(|origin| origins.contains(&origin));
            !settled_earlier
        }) {
            self.defer_resource(control);
        } else {
            self.observe_preformed_alias_entry(control, branch, first_fact);
        }
    }

    fn branch_release_matches(
        &self,
        control: ExpressionId,
        branch: usize,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) -> bool {
        let Some(origins) = self
            .checker
            .branch_capture_releases
            .get(&(self.checker.unit_expression(control), branch))
            .and_then(|required| required.get(&symbol))
        else {
            return true;
        };
        origins.len() == 1
            && state
                .closures
                .get(&symbol)
                .is_some_and(|&closure| origins.contains(&self.checker.unit_expression(closure)))
    }

    fn settled_alternative_releases(
        &self,
        control: ExpressionId,
        entry: usize,
        states: &[ValueState],
        match_facts: &[PlannerDropFact],
    ) -> Vec<UnitSymbolId> {
        let Some(required) = self
            .checker
            .branch_capture_releases
            .get(&(self.checker.unit_expression(control), entry))
        else {
            return Vec::new();
        };
        let released = match_facts
            .iter()
            .filter_map(|fact| match (fact.point(), fact.target()) {
                (
                    PlannerDropPoint::WhenAlternativeMatch {
                        control: id,
                        entry: arm,
                        ..
                    },
                    PlannerDropTarget::Named(symbol),
                ) if id == control && arm == entry => Some(symbol),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        required
            .keys()
            .copied()
            .filter(|symbol| {
                released.contains(symbol)
                    && states.iter().all(|state| state.position(*symbol).is_none())
            })
            .collect()
    }

    /// Each condition is evaluated only on the preceding fallthrough path.
    pub(super) fn when_expression(
        &mut self,
        id: ExpressionId,
        subject: Option<ExpressionId>,
        entries: &[WhenEntry],
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        if let Some(subject) = subject
            && (self.is_string_expression(subject)
                || self.is_nullable_string_expression(subject)
                    && self
                        .checker
                        .typed
                        .nullable_when(self.checker.unit_expression(id))
                        .is_none())
            && !self.shared_string_map_when(id, subject, entries, state)?
            && let Some(continues) = self.try_string_when(id, subject, entries, state)?
        {
            return Ok(continues);
        }
        let usage = self.control_result_usage(id);
        let compared = match subject {
            Some(subject) => {
                self.compared_enum_subject(self.checker.unit_expression(id), subject, entries)?
            }
            None => None,
        };
        if let Some(compared) = compared {
            Self::hold_compared_enum(id, compared, state);
        }
        if let Some(subject) = subject {
            if !self.tested_operand(subject, state)? {
                return Ok(false);
            }
            if self.is_move_only_temporary(subject)
                && (self
                    .checker
                    .typed
                    .nullable_when(self.checker.unit_expression(id))
                    .is_some()
                    || self.enum_when_temporary(subject))
            {
                // The subject is still owned while selecting and evaluating the arm.
                let origin = self.checker.parsed.ast().expressions().get(subject)?.span();
                self.register_pending_temporary(id, subject, origin, false, state)?;
            }
        }
        let mut remaining = Some(state.clone());
        let mut exits = Vec::new();
        let mut exit_branches = Vec::new();
        let control = self.checker.unit_expression(id);
        let closed_after = self.checker.typed.when_closed_after(control);
        let mut custody = self
            .when_resource(id, subject, state)
            .map(|incoming| (incoming, Vec::new()));
        for (entry_index, entry) in entries
            .iter()
            .take(closed_after.unwrap_or(entries.len()))
            .enumerate()
        {
            let mut matched = Vec::new();
            let mut alternatives = Vec::new();
            if entry.else_span.is_some() {
                matched.extend(remaining.take());
            }
            let selector_count = self
                .checker
                .typed
                .when_final_selector_count(control, entry_index)
                .unwrap_or(entry.conditions.len());
            for (alternative, condition) in entry.conditions.iter().take(selector_count).enumerate()
            {
                let Some(mut input) = remaining.take() else {
                    break;
                };
                let (can_match, can_miss) = match condition {
                    WhenCondition::Expression(expression)
                        if subject.is_some() && self.is_unit_enum_case_selector(*expression) =>
                    {
                        (true, true)
                    }
                    WhenCondition::Expression(expression)
                    | WhenCondition::Contains { expression, .. } => {
                        let membership = self.checker.typed.when_membership_receiver(
                            control,
                            entry_index,
                            alternative,
                        ) == Some(self.checker.unit_expression(*expression));
                        let continues = if membership {
                            self.when_membership_query(
                                id,
                                entry_index,
                                alternative,
                                *expression,
                                &mut input,
                            )?
                        } else {
                            self.expression(*expression, DropExpressionUse::Read, &mut input)?
                        };
                        if !continues {
                            break;
                        }
                        self.comma_when.selector_evaluated(
                            control,
                            entry_index,
                            alternative,
                            self.checker.unit_expression(*expression),
                            &input,
                            self.facts.len(),
                        );
                        if subject.is_none() {
                            self.checker.ordinary_condition_outcomes(*expression)
                        } else {
                            (true, true)
                        }
                    }
                    WhenCondition::TypeTest { .. } => (true, true),
                };
                let edges = super::super::control::SelectorEdges::from_normal(
                    Some(input),
                    (can_match, can_miss),
                );
                if let Some(mut incoming) = edges.matched {
                    if let Some(compared) = compared {
                        self.match_compared_enum(
                            id,
                            compared,
                            (entry_index, alternative),
                            &mut incoming,
                        );
                    }
                    matched.push(incoming);
                    alternatives.push(alternative);
                }
                remaining = edges.missed;
                if let (Some(compared), Some(missed)) = (compared, &mut remaining) {
                    self.miss_compared_enum(
                        id,
                        compared,
                        (entry_index, alternative),
                        entries,
                        missed,
                    );
                }
            }
            if matched.is_empty() {
                continue;
            }
            // Ownership checking has already forbidden a shared-body read of a moved owner.
            // Release only each incoming edge's exclusive ASAP obligations before joining.
            let common = matched[0]
                .values
                .iter()
                .filter(|value| {
                    matched
                        .iter()
                        .all(|edge| edge.position(value.symbol).is_some())
                })
                .map(|value| value.symbol)
                .collect::<std::collections::BTreeSet<_>>();
            let first_match_fact = self.facts.len();
            for (alternative, incoming) in alternatives.into_iter().zip(&mut matched) {
                let exclusive = incoming
                    .values
                    .iter()
                    .rev()
                    .filter(|value| !common.contains(&value.symbol))
                    .map(|value| value.symbol)
                    .collect::<Vec<_>>();
                for symbol in exclusive {
                    if !self.branch_release_matches(id, entry_index, symbol, incoming) {
                        self.defer_resource(id);
                        continue;
                    }
                    self.drop_named_asap(
                        PlannerDropPoint::WhenAlternativeMatch {
                            control: id,
                            entry: entry_index,
                            alternative,
                        },
                        symbol,
                        incoming,
                    );
                }
            }
            self.comma_when
                .alternative_rows(control, entry_index, first_match_fact, &self.facts);
            // Conditional resource obligations remain deferred, never silently intersected.
            let settled = self.settled_alternative_releases(
                id,
                entry_index,
                &matched,
                &self.facts[first_match_fact..],
            );
            let mut branch = self.merge_resource_states(id, matched);
            self.drop_branch_entry(id, entry_index, &settled, &mut branch);
            self.enter_root_branch_arm(id, entry_index);
            let alias = self.start_alias_arm(id, entry_index);
            if let Some((incoming, _)) = &custody {
                self.partial_resource.when_arm =
                    Some(WhenArm::begin(entry_index, incoming, &branch));
            }
            let evaluated = self.control_body(entry.body, usage, &mut branch);
            let observed = custody
                .as_ref()
                .and_then(|_| self.partial_resource.when_arm.take());
            self.leave_root_branch_arm(id, entry_index);
            if evaluated? {
                self.drop_branch_exit(id, entry_index, &mut branch);
                self.finish_alias_arm(id, entry_index, alias);
                self.finish_pending_temporaries(
                    id,
                    PlannerDropPoint::AfterExpression(id),
                    &mut branch,
                );
                if let Some((incoming, edges)) = &mut custody {
                    if let Some(edge) = observed.and_then(|arm| arm.finish(incoming, &branch)) {
                        edges.push(edge);
                    } else {
                        custody = None;
                    }
                }
                exits.push(branch);
                exit_branches.push(entry_index);
            }
        }
        if let Some(mut implicit) = remaining.filter(|_| closed_after.is_none()) {
            self.drop_branch_entry(id, entries.len(), &[], &mut implicit);
            self.drop_branch_exit(id, entries.len(), &mut implicit);
            self.finish_pending_temporaries(
                id,
                PlannerDropPoint::AfterExpression(id),
                &mut implicit,
            );
            exits.push(implicit);
            exit_branches.push(entries.len());
        }
        let continues = !exits.is_empty();
        if self.function_tail != Some(id)
            && let Some((incoming, edges)) = &custody
            && let ([first, second], [left, right]) = (edges.as_slice(), exits.as_slice())
            && let Some((consumed, retained, take, missing, live)) =
                match (first.custody, second.custody) {
                    (Custody::Consumed(take), Custody::Retained) => {
                        Some((first.entry, second.entry, take, left, right))
                    }
                    (Custody::Retained, Custody::Consumed(take)) => {
                        Some((second.entry, first.entry, take, right, left))
                    }
                    _ => None,
                }
        {
            self.partial_resource.when_join = super::when_resource::Candidate::observe(
                self.checker,
                &self.loan_region_index,
                id,
                (consumed, retained, take),
                incoming,
                (state, missing, live),
            )
            .map(Box::new);
        }
        if let Some((incoming, edges)) = custody
            // Implicit fallthrough has no explicit body predecessor.
            && edges.len() == exits.len()
            && edges.iter().any(|edge| matches!(edge.custody, Custody::Consumed(_)))
            && edges.iter().any(|edge| edge.custody == Custody::Retained)
            // Knowing which predecessor owns the subject does not authorize an
            // early release. A continuation still needs an SSA carrier and a
            // checked lexical exit. The ordinary resource merge defers it below.
            && self.function_tail == Some(id)
            && edges.iter().zip(&exits).all(|(edge, state)| {
                matches!(edge.custody, Custody::Consumed(_)) || state.values.last() == Some(incoming)
            })
        {
            for (edge, state) in edges.into_iter().zip(&mut exits) {
                if edge.custody == Custody::Retained {
                    self.drop_named(
                        PlannerDropPoint::BranchExit {
                            control: id,
                            branch: edge.entry,
                        },
                        incoming.symbol,
                        state,
                    );
                }
            }
        }
        self.settle_replaced_exits(id, &exit_branches, &mut exits);
        #[cfg(feature = "loan-observation-test-support")]
        super::row03_private::terminal(self, id, &exit_branches, &exits);
        #[cfg(test)]
        let probe_outcomes = (exit_branches.contains(&0), exit_branches.contains(&1));
        #[cfg(test)]
        super::c1_raw_join_probe::branch(
            self,
            id,
            super::c1_raw_join_probe::Phase::BeforeMerge,
            probe_outcomes,
            &exits,
        );
        self.settle_conditional_branches(id, &exit_branches, &mut exits);
        *state = self.merge_resource_states(id, exits);
        #[cfg(test)]
        super::c1_raw_join_probe::branch(
            self,
            id,
            super::c1_raw_join_probe::Phase::AfterMerge,
            probe_outcomes,
            std::slice::from_ref(state),
        );
        Ok(continues)
    }

    fn when_resource<'s>(
        &self,
        id: ExpressionId,
        subject: Option<ExpressionId>,
        state: &'s ValueState,
    ) -> Option<&'s OwnedValue> {
        let typed = self.checker.typed;
        if self.partial_resource.when_arm.is_some()
            || self.scope_depth != 1
            || !self.loop_boundaries.is_empty()
            || !settled(state)
            || state.lambda.is_some()
            || typed.expression_type(self.checker.unit_expression(id))?
                != typed.types().builtin(super::BuiltinType::Unit)?
        {
            return None;
        }
        let subject = subject?;
        let node = self.checker.parsed.ast().expressions().get(subject).ok()?;
        if !matches!(node.payload(), crate::parser::Expression::Name)
            || self.checker.is_mutable_place(subject).ok()?
        {
            return None;
        }
        let symbol = self.checker.reference_symbol(node.span())?;
        let incoming = &state.values[state.position(symbol)?];
        // OwnedValue equality deliberately ignores indexed generations. Only
        // immutable, non-indexed roots outside loops have one lexical generation.
        if incoming.indexed_generation.is_some() {
            return None;
        }
        let ty = typed.symbol_type(symbol)?;
        if typed.is_resource_type(ty) == Some(true) {
            return Some(incoming);
        }
        // Existing function-tail and Result-if proofs keep their old resource
        // classifier. Only the independently authenticated non-tail lexical
        // callable Result when may enter this distinct custody observer.
        (self.function_tail != Some(id)
            && matches!(
                self.checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(id)
                    .ok()?
                    .payload(),
                crate::parser::Expression::When { .. }
            )
            && super::when_resource::lexical_callable_root(self.checker, ty).is_some())
        .then_some(incoming)
    }

    pub(super) fn enum_when_temporary(&self, subject: ExpressionId) -> bool {
        let typed = self.checker.typed;
        let Some(ty) = typed.expression_type(self.checker.unit_expression(subject)) else {
            return false;
        };
        let root = match typed.types().get(ty) {
            Some(UnitTypeKind::EnumCase { root, .. }) => *root,
            Some(UnitTypeKind::Nullable(inner)) => match typed.types().get(*inner) {
                Some(UnitTypeKind::EnumCase { root, .. }) => *root,
                _ => *inner,
            },
            _ => ty,
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(root) else {
            return false;
        };
        typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::EnumClass)
    }

    fn is_unit_enum_case_selector(&self, mut expression: ExpressionId) -> bool {
        while let Ok(node) = self.checker.parsed.ast().expressions().get(expression) {
            if let crate::parser::Expression::Group { expression: inner } = node.payload() {
                expression = *inner;
            } else {
                break;
            }
        }
        let id = self.checker.unit_expression(expression);
        self.checker
            .typed
            .construction(id)
            .is_some_and(|descriptor| {
                descriptor.expression() == id
                    && descriptor.arguments().is_empty()
                    && matches!(
                        descriptor.target(),
                        crate::type_checking::UnitConstructionTarget::EnumCase(_)
                    )
            })
    }

    /// 让 control result 的内部 owner 交付只作用于分支 body 的最后一个表达式。
    pub(super) fn control_body(
        &mut self,
        id: StatementId,
        usage: DropExpressionUse,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self.evaluate_control_body(id, usage, state)?.1.continues)
    }

    /// Preserve the actual tail expression and its evaluation-frame token. This does
    /// not admit result-valued control flow or add an owner/choice definition.
    /// Callers must still prove delivery before interpreting the optional token.
    pub(super) fn evaluate_control_body(
        &mut self,
        id: StatementId,
        usage: DropExpressionUse,
        state: &mut ValueState,
    ) -> Result<(Option<ExpressionId>, EvaluatedOwner), OwnershipCheckingError> {
        // A sealed branch arm returns Unit and closes its loan at a statement,
        // not at an implicit value-producing tail. Run actual statement End hooks;
        // the final independent planner End is checked before publishing the pair.
        if self
            .checker
            .no_carry_proofs
            .iter()
            .any(|proof| matches!(proof, crate::ownership_checking::loop_no_carry::Proof::Branch(_, arms) | crate::ownership_checking::loop_no_carry::Proof::CounterBranch(_, arms, _) | crate::ownership_checking::loop_no_carry::Proof::BreakBranch(_, arms, _) | crate::ownership_checking::loop_no_carry::Proof::CounterBreakBranch(_, arms, _, _) if arms.iter().any(|arm| arm.body == id)))
        {
            return Ok((
                None,
                EvaluatedOwner {
                    replace_consumer: None,
                    continues: self.statement(id, state)?,
                    owner: None,
                },
            ));
        }
        let payload = self
            .checker
            .parsed
            .ast()
            .statements()
            .get(id)?
            .payload()
            .clone();
        let elements = match payload {
            Statement::ControlBody { elements } => elements,
            Statement::Expression { expression } => {
                return self.control_tail(expression, usage, state);
            }
            _ => {
                return Ok((
                    None,
                    EvaluatedOwner {
                        replace_consumer: None,
                        continues: self.statement(id, state)?,
                        owner: None,
                    },
                ));
            }
        };
        self.scope_depth += 1;
        let frame = self.scope_depth;
        let Some((&tail, prefix)) = elements.split_last() else {
            self.scope_depth -= 1;
            return Ok((
                None,
                EvaluatedOwner {
                    replace_consumer: None,
                    continues: true,
                    owner: None,
                },
            ));
        };
        for &element in prefix {
            if !self.statement(element, state)? {
                self.scope_depth -= 1;
                return Ok((
                    None,
                    EvaluatedOwner {
                        replace_consumer: None,
                        continues: false,
                        owner: None,
                    },
                ));
            }
        }
        let tail_node = self.checker.parsed.ast().statements().get(tail)?;
        let result = match tail_node.payload() {
            Statement::Expression { expression } => self.control_tail(*expression, usage, state)?,
            _ => (
                None,
                EvaluatedOwner {
                    replace_consumer: None,
                    continues: self.statement(tail, state)?,
                    owner: None,
                },
            ),
        };
        if result.1.continues {
            self.drop_scope(frame, PlannerDropPoint::AfterStatement(id), state);
        }
        self.scope_depth -= 1;
        Ok(result)
    }

    fn control_tail(
        &mut self,
        expression: ExpressionId,
        usage: DropExpressionUse,
        state: &mut ValueState,
    ) -> Result<(Option<ExpressionId>, EvaluatedOwner), OwnershipCheckingError> {
        let mut result = self.evaluate_owner_expression(expression, usage, state)?;
        if result.continues
            && usage == DropExpressionUse::Read
            && self.is_move_only_temporary(expression)
        {
            let span = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(expression)?
                .span();
            self.push_fact(PlannerDropFact::new(
                PlannerDropPoint::AfterExpression(expression),
                PlannerDropTarget::Temporary(expression),
                span,
            ));
        }
        // Read does not deliver an owner, including a temporary just cleaned above.
        if usage != DropExpressionUse::Consume {
            result.owner = None;
        }
        Ok((Some(expression), result))
    }

    pub(super) fn control_result_usage(&self, expression: ExpressionId) -> DropExpressionUse {
        if self.is_move_only_temporary(expression) {
            DropExpressionUse::Consume
        } else {
            DropExpressionUse::Read
        }
    }
}

#[cfg(test)]
mod when_custody_tests {
    use super::{Custody, OwnedValue, ValueState, WhenArm};
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn when_custody_pairs_actual_take_and_exit_with_explicit_entry() {
        let fixture =
            Fixture::new(&[("main.ko", r#"fun run(): Unit { val m = "a"; println(m) }"#)]);
        let symbol = fixture.local(0, "m");
        let span = fixture.parsed[0]
            .ast()
            .expressions()
            .get(fixture.expression(0, r#""a""#))
            .unwrap()
            .span();
        let incoming = OwnedValue {
            indexed_generation: None,
            owner: None,
            symbol,
            origin: span,
            declaration: span,
            scope_depth: 1,
        };
        let mut live = ValueState::default();
        live.insert(incoming.clone());
        let missing = ValueState::default();
        let begin = || WhenArm::begin(3, &incoming, &live);
        let retained = begin().finish(&incoming, &live).unwrap();
        assert_eq!(retained.entry, 3);
        assert!(retained.custody == Custody::Retained);
        assert!(begin().finish(&incoming, &missing).is_none());
        let take = fixture.expression(0, r#""a""#);
        let taken = || {
            let mut arm = begin();
            arm.observe_take(take, symbol, Some(&incoming));
            arm
        };
        let consumed = taken().finish(&incoming, &missing).unwrap();
        assert_eq!(consumed.entry, 3);
        assert!(consumed.custody == Custody::Consumed(take));
        assert!(taken().finish(&incoming, &live).is_none());
        let mut mixed = taken();
        mixed.observe_join(&[live.clone(), missing.clone()]);
        assert!(mixed.finish(&incoming, &missing).is_none());
        let mut rebound = live.clone();
        rebound.values[0].indexed_generation = Some(std::sync::Arc::new(()));
        assert!(begin().finish(&incoming, &rebound).is_none());
        let mut duplicate = taken();
        duplicate.observe_take(take, symbol, Some(&incoming));
        assert!(duplicate.finish(&incoming, &missing).is_none());
    }
}
