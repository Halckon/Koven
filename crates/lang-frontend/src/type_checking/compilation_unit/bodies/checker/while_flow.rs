//! 循环回边的保守失效。while 条件每轮检查，for source 在进入前已求值。
use super::{flow::FlowKey, *};
use crate::parser::{BinaryOperator, PrefixOperator};
use crate::type_checking::flow_effects::{
    collect_normal_expression_mutation_targets, collect_repeating_mutation_targets,
};

#[derive(Clone, Default)]
pub(super) struct PendingLoopExits {
    breaks: Option<BTreeSet<FlowKey>>,
    // Ordinary completion keeps branches whose absence requires value folding.
    ordinary_break: bool,
    ordinary_continue: bool,
    suppress_ordinary_break: bool,
    continues: BTreeSet<FlowKey>,
}

pub(super) struct LoopCompletion {
    pub(super) pending_exit: bool,
    pub(super) falls_through: bool,
    pub(super) body_has_no_loop_successor: bool,
}

#[derive(Clone, Copy)]
pub(super) enum LoopJump {
    Break,
    Continue,
}

// Pending reachability follows known Boolean edges. Ordinary completion stays
// conservative for return checking and lowering.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PendingControlSite {
    Expression(UnitExpressionId),
    Statement(UnitStatementId),
}

#[derive(Clone, Default)]
pub(super) struct PendingBooleanEdges {
    pub(super) yes: Option<BTreeSet<FlowKey>>,
    pub(super) no: Option<BTreeSet<FlowKey>>,
}

impl PendingBooleanEdges {
    fn merge(&mut self, other: Self) {
        if let Some(yes) = other.yes {
            self.yes.get_or_insert_with(BTreeSet::new).extend(yes);
        }
        if let Some(no) = other.no {
            self.no.get_or_insert_with(BTreeSet::new).extend(no);
        }
    }
}

impl BodyChecker<'_> {
    pub(super) fn note_pending_exit(&mut self, site: PendingControlSite, reachable: bool) {
        if reachable {
            self.pending_abrupt_sites.remove(&site);
        } else {
            self.pending_abrupt_sites.insert(site);
        }
    }

    pub(super) fn note_pending_statement_exit(
        &mut self,
        source: SourceUnitId,
        statement: StatementId,
        reachable: bool,
    ) {
        self.note_pending_exit(
            PendingControlSite::Statement(UnitStatementId::new(source, statement)),
            reachable,
        );
    }

    pub(super) fn has_pending_statement_exit(
        &self,
        source: SourceUnitId,
        statement: StatementId,
        result: ExpressionCheck,
    ) -> bool {
        result.falls_through
            && !self
                .pending_abrupt_sites
                .contains(&PendingControlSite::Statement(UnitStatementId::new(
                    source, statement,
                )))
    }

    pub(super) fn has_pending_expression_exit(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
        result: ExpressionCheck,
    ) -> Result<bool, CompilationUnitTypeError> {
        Ok(result.falls_through
            && !self
                .expression_has_pending_abrupt_exit(source, expression)
                .map_err(TypeCheckingError::from)?)
    }

    fn expression_has_pending_abrupt_exit(
        &self,
        source: SourceUnitId,
        mut expression: ExpressionId,
    ) -> Result<bool, crate::ast::AstError> {
        let ast = self.file(source).ast();
        loop {
            if self
                .pending_abrupt_sites
                .contains(&PendingControlSite::Expression(UnitExpressionId::new(
                    source, expression,
                )))
            {
                return Ok(true);
            }
            match ast.expressions().get(expression)?.payload() {
                Expression::Group { expression: inner }
                | Expression::Cast {
                    expression: inner, ..
                }
                | Expression::TypeTest {
                    expression: inner, ..
                }
                | Expression::Prefix { operand: inner, .. }
                | Expression::NonNullAssert { operand: inner, .. }
                | Expression::Member {
                    receiver: inner, ..
                }
                | Expression::Propagate { value: inner, .. }
                | Expression::CallableReference {
                    receiver: Some(inner),
                    ..
                } => expression = *inner,
                _ => return Ok(false),
            }
        }
    }

    pub(super) fn boolean_pending_edges(
        &self,
        source: SourceUnitId,
        mut expression: ExpressionId,
        flow: &FlowVersions,
    ) -> Result<PendingBooleanEdges, CompilationUnitTypeError> {
        let ast = self.file(source).ast();
        let mut negated = false;
        loop {
            match ast
                .expressions()
                .get(expression)
                .map_err(TypeCheckingError::from)?
                .payload()
            {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } => {
                    expression = *operand;
                    negated = !negated;
                }
                _ => break,
            }
        }
        let mut edges = if let Some(edges) = self
            .pending_boolean_edges
            .get(&UnitExpressionId::new(source, expression))
        {
            edges.clone()
        } else {
            let outcomes = &self.indexes.syntactic_boolean_outcomes[source.index()];
            let is_true = outcomes.rhs_is_required(expression, BinaryOperator::LogicalAnd);
            let is_false = outcomes.rhs_is_required(expression, BinaryOperator::LogicalOr);
            PendingBooleanEdges {
                yes: (!is_false).then(|| flow.pending_keys().collect()),
                no: (!is_true).then(|| flow.pending_keys().collect()),
            }
        };
        if negated {
            std::mem::swap(&mut edges.yes, &mut edges.no);
        }
        Ok(edges)
    }

    pub(super) fn merge_boolean_branch(
        &self,
        edges: &mut PendingBooleanEdges,
        source: SourceUnitId,
        body: StatementId,
        flow: &FlowVersions,
    ) -> Result<(), CompilationUnitTypeError> {
        if let Some(tail) =
            crate::type_checking::control_body::tail_expression(self.file(source), body)?
        {
            edges.merge(self.boolean_pending_edges(source, tail, flow)?);
        }
        Ok(())
    }

    pub(super) fn record_pending_loop_jump(
        &mut self,
        expression: UnitExpressionId,
        jump: LoopJump,
    ) {
        if let Some(exits) = self.pending_loop_exits.last_mut() {
            if !exits.suppress_ordinary_break {
                match jump {
                    LoopJump::Break => exits.ordinary_break = true,
                    LoopJump::Continue => exits.ordinary_continue = true,
                }
            }
            if self.body_path_reachable {
                self.unreachable_loop_jumps.remove(&expression);
            } else {
                self.unreachable_loop_jumps.insert(expression);
            }
            if self.loop_depth <= self.suppressed_loop_depth {
                return;
            }
            let pending = self.flow_versions.pending_keys();
            match jump {
                LoopJump::Break => exits
                    .breaks
                    .get_or_insert_with(BTreeSet::new)
                    .extend(pending),
                LoopJump::Continue => exits.continues.extend(pending),
            }
        }
    }

    /// Isolate structurally unreachable jumps while checking their syntax for diagnostics.
    /// An inner loop still gets a fresh frame for its own completion.
    pub(super) fn check_loop_paths<T>(
        &mut self,
        ordinary: bool,
        pending: bool,
        check: impl FnOnce(&mut Self) -> Result<T, CompilationUnitTypeError>,
    ) -> Result<T, CompilationUnitTypeError> {
        let previous = self.pending_loop_exits.last_mut().map(|frame| {
            let previous = frame.suppress_ordinary_break;
            frame.suppress_ordinary_break |= !ordinary;
            previous
        });
        let result = self.check_loop_reachable(pending, check);
        if let (Some(previous), Some(frame)) = (previous, self.pending_loop_exits.last_mut()) {
            frame.suppress_ordinary_break = previous;
        }
        result
    }

    pub(super) fn check_loop_reachable<T>(
        &mut self,
        reachable: bool,
        check: impl FnOnce(&mut Self) -> Result<T, CompilationUnitTypeError>,
    ) -> Result<T, CompilationUnitTypeError> {
        let previous = self.suppressed_loop_depth;
        let previous_body_reachability = self.body_path_reachable;
        self.body_path_reachable &= reachable;
        let previous_return_reachability = self
            .pending_callable_returns
            .as_ref()
            .map(|frame| frame.reachable);
        if !reachable {
            self.suppressed_loop_depth = self.loop_depth;
            if let Some(frame) = &mut self.pending_callable_returns {
                frame.reachable = false;
            }
        }
        let result = check(self);
        self.suppressed_loop_depth = previous;
        self.body_path_reachable = previous_body_reachability;
        if let (Some(frame), Some(reachable)) = (
            &mut self.pending_callable_returns,
            previous_return_reachability,
        ) {
            frame.reachable = reachable;
        }
        result
    }

    pub(super) fn normal_flow_expression_completes(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<bool, crate::ast::AstError> {
        Ok(self.operand_falls_through(source, expression)
            && !self.expression_has_pending_abrupt_exit(source, expression)?)
    }

    pub(super) fn expression_flow_writes(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<BTreeSet<FlowKey>, CompilationUnitTypeError> {
        Ok(collect_normal_expression_mutation_targets(
            &self.indexes.syntactic_boolean_outcomes[source.index()],
            expression,
            |call| {
                !self
                    .inactive_inout_calls
                    .contains(&UnitExpressionId::new(source, call))
            },
            |rhs| self.normal_flow_expression_completes(source, rhs),
            |branch| {
                Ok(!self
                    .pending_abrupt_sites
                    .contains(&PendingControlSite::Statement(UnitStatementId::new(
                        source, branch,
                    ))))
            },
            |jump| {
                !self.body_path_reachable
                    || !self
                        .unreachable_loop_jumps
                        .contains(&UnitExpressionId::new(source, jump))
            },
        )
        .map_err(TypeCheckingError::from)?
        .into_iter()
        .filter_map(|target| self.stable_flow_key(source, target))
        .collect())
    }

    pub(super) fn check_repeating_flow(
        &mut self,
        source: SourceUnitId,
        condition: Option<ExpressionId>,
        body: StatementId,
        return_type: UnitTypeId,
        return_span: Option<Span>,
        can_exhaust: bool,
    ) -> Result<LoopCompletion, CompilationUnitTypeError> {
        let outcomes = &self.indexes.syntactic_boolean_outcomes[source.index()];
        let targets = collect_repeating_mutation_targets(outcomes, condition, body)
            .map_err(TypeCheckingError::from)?;
        let writes: BTreeSet<_> = targets
            .into_iter()
            .filter_map(|target| self.flow_root(source, target))
            .collect();
        for &key in &writes {
            if self.is_stable_flow_root(key) {
                self.invalidate_flow_key(key);
            }
        }
        let head = self.flow_facts.clone();
        let mut head_versions = self.flow_versions.clone();
        let site = UnitStatementId::new(source, body);
        let replay = self
            .loop_replay_sites
            .contains(&site)
            .then(|| self.trial_state());
        loop {
            let (condition_edges, (ordinary_enters, ordinary_exhausts)) = if let Some(condition) =
                condition
            {
                let boolean = self.builtin(BuiltinType::Boolean);
                let previous = std::mem::replace(&mut self.checking_loop_condition, true);
                let checked =
                    self.check_expression(source, condition, Some(boolean), None, return_type);
                self.checking_loop_condition = previous;
                let checked = checked?;
                let completes = self.has_pending_expression_exit(source, condition, checked)?;
                if completes && checked.ty == boolean {
                    // The inner while header runs at the surrounding loop depth.
                    // Its body is deliberately not granted the outer provider receipt.
                    self.record_map_value_presence(source, condition);
                }
                let edges = if completes {
                    self.boolean_pending_edges(source, condition, &self.flow_versions)?
                } else {
                    PendingBooleanEdges::default()
                };
                if let Some(yes) = &edges.yes {
                    self.flow_versions.set_pending_keys(yes.iter().copied());
                }
                let (true_facts, _) = self.condition_facts(source, condition)?;
                self.flow_facts = self
                    .flow_facts
                    .with_conditions(self.signatures.types(), &true_facts);
                let ordinary =
                    self.parts
                        .structural_boolean_outcomes_at(source, self.file(source), condition);
                (Some(edges), ordinary)
            } else {
                (None, (true, can_exhaust))
            };
            let enters_body = condition_edges
                .as_ref()
                .is_none_or(|edges| edges.yes.is_some());
            self.pending_loop_exits.push(PendingLoopExits::default());
            let result = self.check_loop_body(
                source,
                body,
                return_type,
                return_span,
                ordinary_enters,
                enters_body,
            );
            let exits = self.pending_loop_exits.pop().expect("current loop frame");
            let result = result?;

            let normal_backedge = (enters_body
                && self.has_pending_statement_exit(source, body, result))
            .then(|| self.flow_versions.pending_keys());
            let backedges = normal_backedge.into_iter().flatten().chain(exits.continues);
            // Recovery writebacks can also come from invoked captures. Only
            // bindings tracked at entry can grow, irrespective of their syntax.
            if head_versions.mark_pending(backedges) {
                if let Some(baseline) = &replay {
                    // Each replay can only add a pending entry binding. All
                    // provisional diagnostics and descriptors are rolled back.
                    self.restore_trial_state(baseline.clone());
                    self.flow_versions.take_pending_from(head_versions.clone());
                    continue;
                }
                self.discovered_loop_heads.insert(site);
            }

            let mut exit_versions = head_versions.clone();
            exit_versions.clear_pending();
            let exhausts = if let Some(edges) = condition_edges {
                if let Some(no) = edges.no {
                    exit_versions.mark_pending(no);
                    true
                } else {
                    false
                }
            } else {
                if can_exhaust || exits.breaks.is_none() {
                    exit_versions.mark_pending(head_versions.pending_keys());
                }
                can_exhaust
            };
            let pending_exit = exhausts || exits.breaks.is_some();
            if let Some(breaks) = exits.breaks {
                exit_versions.mark_pending(breaks);
            }
            self.flow_facts = head;
            self.flow_versions = flow::merge_flow_versions(&head_versions, &self.flow_versions);
            self.flow_versions.take_pending_from(exit_versions);
            return Ok(LoopCompletion {
                pending_exit,
                falls_through: ordinary_exhausts || exits.ordinary_break,
                body_has_no_loop_successor: ordinary_enters
                    && !result.falls_through
                    && !exits.ordinary_break
                    && !exits.ordinary_continue,
            });
        }
    }
}
