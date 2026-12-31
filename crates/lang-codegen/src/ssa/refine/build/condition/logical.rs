//! Proof transport between short-circuit operands and their result edges.
use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitConditionalOwnerEdge, UnitDropPoint, UnitShortCircuitRhs},
    parser::{BinaryOperator, Expression, PrefixOperator},
    source::Span,
    type_checking::UnitExpressionId,
};

use super::super::{
    Builder, Lowered, View, expression::ConditionValue, short_range_index::ShortRanges,
    when::PredecessorBranch,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::body::{BlockRef, ROp, RStmt, RTerm, Slot},
};

#[derive(Clone, Copy)]
pub(super) enum ProofEdges {
    Neither,
    True,
    False,
    Both,
}

impl ProofEdges {
    fn edge(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }

    pub(super) fn allows(self, edge: bool) -> bool {
        matches!(
            (self, edge),
            (Self::Both, _) | (Self::True, true) | (Self::False, false)
        )
    }

    /// 只保留一条边。
    fn only(self, edge: bool) -> Self {
        if self.allows(edge) {
            Self::edge(edge)
        } else {
            Self::Neither
        }
    }

    pub(super) fn negated(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            other => other,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ConditionViews {
    pub(super) ordinary: ProofEdges,
    pub(super) borrowed: ProofEdges,
}

impl ConditionViews {
    pub(super) fn normal(views: bool) -> Self {
        let edges = if views {
            ProofEdges::True
        } else {
            ProofEdges::Neither
        };
        Self {
            ordinary: edges,
            borrowed: edges,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ConditionInput {
    pub(super) expression: ExpressionId,
    pub(super) when_true: BlockRef,
    pub(super) when_false: BlockRef,
    pub(super) views: ConditionViews,
    pub(super) control_span: Option<Span>,
    pub(super) fold_literal: bool,
}

impl ConditionInput {
    fn operand(
        expression: ExpressionId,
        when_true: BlockRef,
        when_false: BlockRef,
        views: ConditionViews,
    ) -> Self {
        Self {
            expression,
            when_true,
            when_false,
            views,
            control_span: None,
            fold_literal: true,
        }
    }
}

#[derive(Clone, Copy)]
struct LogicalCondition {
    expression: ExpressionId,
    and: bool,
    left: ExpressionId,
    right: ExpressionId,
    when_true: BlockRef,
    when_false: BlockRef,
    views: ConditionViews,
}

#[derive(Clone, Copy)]
struct LogicalEdges {
    middle: BlockRef,
    skip: BlockRef,
    rhs_branch: usize,
}

impl LogicalEdges {
    fn targets(self, and: bool) -> (BlockRef, BlockRef) {
        if and {
            (self.middle, self.skip)
        } else {
            (self.skip, self.middle)
        }
    }
}

enum LogicalLeft {
    Branch(LogicalEdges, ConditionViews),
    Required(RequiredLeft),
}

enum RequiredLeft {
    Jump(BlockRef),
    RightCondition,
    RightMustDiverge,
    Join(LogicalEdges, BlockRef),
}

enum ResumeCondition {
    Branch(LogicalCondition, LogicalEdges),
    Value {
        condition: LogicalCondition,
        action: RequiredLeft,
        value: ConditionValue,
        loan_depth: usize,
    },
    Right(Box<LogicalRhs>),
}

type SkippedState = (
    BTreeSet<UnitSymbolId>,
    BTreeMap<UnitExpressionId, Slot>,
    Vec<View>,
);

struct LogicalRhs {
    condition: LogicalCondition,
    skip: BlockRef,
    rhs_point: UnitDropPoint,
    outer_loans: Vec<Slot>,
    outer_ranges: ShortRanges,
    skip_state: Option<SkippedState>,
    skip_bridge: Option<BlockRef>,
    inherited: Vec<Slot>,
    evaluated_true: BlockRef,
    evaluated_false: BlockRef,
    carrying_target: Option<BlockRef>,
    carry_ordinary: bool,
    carry_bypass: bool,
}

impl Builder<'_, '_> {
    /// An entered predicate whose arguments exit cannot reach the element
    /// read. The short-circuit bypass keeps the original projection.
    pub(super) fn required_condition_operand(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.index_receiver_loans.is_empty() {
            return self.required(expression);
        }
        // Required operands can retain groups and negations. Inspect their
        // inner call's facts but always lower the original expression.
        let nodes = self.inputs.parsed.ast().expressions();
        let mut id = self.unit(expression);
        while self.inputs.typed.expression_falls_through(id) == Some(false) {
            match nodes.get(id.expression()).map(|node| node.payload()) {
                Ok(Expression::Group { expression }) => id = self.unit(*expression),
                Ok(Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                }) => id = self.unit(*operand),
                Ok(Expression::Call { .. })
                    if self.inputs.owned.call_site_was_entered(id)
                        && self.inputs.owned.call_may_dispatch(id) == Some(false) =>
                {
                    self.lower_exiting_index_arm(self.span(expression), |builder| {
                        builder.expression(expression)
                    })?;
                    return Ok(None);
                }
                _ => break,
            }
        }
        self.required(expression)
    }

    /// Short-circuit: Basic numbers the evaluated exit 0 and the skip 1. Const
    /// carries its own true/false edge numbering. A joined outcome keeps only
    /// borrowed nullable proofs established on every reachable path.
    pub(super) fn lower_condition_chain(
        &mut self,
        mut input: ConditionInput,
    ) -> Result<(), LoweringError> {
        let mut pending = Vec::new();
        'lower: loop {
            loop {
                let (payload, span) = self.node(input.expression)?;
                let condition = match payload {
                    Expression::Group { expression } => {
                        input.expression = expression;
                        continue;
                    }
                    Expression::Prefix {
                        operator: PrefixOperator::Not,
                        operand,
                        ..
                    } => {
                        std::mem::swap(&mut input.when_true, &mut input.when_false);
                        input.views = ConditionViews {
                            ordinary: if input.control_span.is_some()
                                && self.inputs.negated_rc_null_test(input.expression).is_some()
                            {
                                input.views.ordinary.negated()
                            } else {
                                ProofEdges::Neither
                            },
                            borrowed: input.views.borrowed.negated(),
                        };
                        input.expression = operand;
                        continue;
                    }
                    Expression::Binary {
                        left,
                        operator:
                            operator @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                        right,
                        ..
                    } => LogicalCondition {
                        expression: input.expression,
                        and: operator == BinaryOperator::LogicalAnd,
                        left,
                        right,
                        when_true: input.when_true,
                        when_false: input.when_false,
                        views: input.views,
                    },
                    _ => {
                        if let Some(receipt) = self
                            .inputs
                            .typed
                            .map_value_presence(self.unit(input.expression))
                        {
                            self.map_value_presence_branch(input, &payload, span, receipt)?;
                        } else {
                            self.condition_atom(input, payload, span)?;
                        }
                        break;
                    }
                };
                match self.prepare_logical(condition) {
                    LogicalLeft::Branch(edges, views) => {
                        pending.push(ResumeCondition::Branch(condition, edges));
                        let (yes, no) = edges.targets(condition.and);
                        input = ConditionInput::operand(condition.left, yes, no, views);
                    }
                    LogicalLeft::Required(action) => {
                        if let Some(next) =
                            self.prepare_required_left(condition, action, &mut pending)?
                        {
                            input = next;
                        } else {
                            break;
                        }
                    }
                }
            }
            while let Some(resume) = pending.pop() {
                let next = match resume {
                    ResumeCondition::Branch(condition, edges) => {
                        self.prepare_logical_rhs(condition, edges, &mut pending)?
                    }
                    ResumeCondition::Value {
                        condition,
                        action,
                        value,
                        loan_depth,
                    } => {
                        let result = self.finish_condition_value(value)?;
                        self.finish_required_value(
                            condition,
                            action,
                            loan_depth,
                            result,
                            &mut pending,
                        )?
                    }
                    ResumeCondition::Right(rhs) => {
                        self.finish_logical_rhs(*rhs)?;
                        None
                    }
                };
                if let Some(next) = next {
                    input = next;
                    continue 'lower;
                }
            }
            return Ok(());
        }
    }

    fn prepare_required_left(
        &mut self,
        condition: LogicalCondition,
        action: RequiredLeft,
        pending: &mut Vec<ResumeCondition>,
    ) -> Result<Option<ConditionInput>, LoweringError> {
        let left = condition.left;
        let (payload, span) = self.node(left)?;
        if !matches!(
            payload,
            Expression::Binary {
                operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
                ..
            }
        ) {
            let continues = self.required_condition_operand(left)?.is_some();
            return self.finish_required_logical(condition, action, continues, pending);
        }
        let loan_depth = self.pending_call_loans.len();
        let value = match self.special_expression(left, span)? {
            Some(value) => Some(value),
            None => self.named_null_comparison_value(left, span)?,
        };
        if let Some(value) = value {
            return self.finish_required_value(condition, action, loan_depth, value, pending);
        }
        let value = self.prepare_condition_value(left, span)?;
        let input = ConditionInput {
            expression: left,
            when_true: value.when_true,
            when_false: value.when_false,
            views: ConditionViews::normal(false),
            control_span: None,
            fold_literal: false,
        };
        pending.push(ResumeCondition::Value {
            condition,
            action,
            value,
            loan_depth,
        });
        Ok(Some(input))
    }

    /// Allocate this node's exits before following its left operand.
    fn prepare_logical(&mut self, condition: LogicalCondition) -> LogicalLeft {
        let LogicalCondition {
            expression,
            and,
            right,
            when_true,
            when_false,
            views,
            ..
        } = condition;
        // 右侧总能使用左侧的证明；自有所有者的证明是否带出，由右侧结束时的外层边决定。
        let operand_views = ConditionViews {
            ordinary: ProofEdges::edge(and),
            borrowed: ProofEdges::edge(and),
        };
        let left_views = ConditionViews {
            borrowed: if views.borrowed.allows(!and) {
                ProofEdges::Both
            } else {
                operand_views.borrowed
            },
            ..operand_views
        };
        let control = self.unit(expression);
        // A constant left operand fixes the plan: `Never` yields the left value and skips the
        // right operand; `Always` evaluates the left operand and yields the right value.
        let rhs_branch = if let Some(plan) = self
            .inputs
            .constant_owned
            .and_then(|owned| owned.short_circuit_at(control))
        {
            match plan.rhs() {
                UnitShortCircuitRhs::Never => {
                    self.unreachable_drop_scopes.push(self.span(right));
                    let target = if and { when_false } else { when_true };
                    return LogicalLeft::Required(RequiredLeft::Jump(target));
                }
                UnitShortCircuitRhs::Always => {
                    return LogicalLeft::Required(RequiredLeft::RightCondition);
                }
                UnitShortCircuitRhs::Conditional => plan.rhs_branch(),
            }
        } else {
            0
        };
        if self.inputs.typed.expression_falls_through(control) == Some(false) {
            // If the left side completes, the frontend proved the RHS is required
            // and has no normal exit. Do not synthesize a skipped predecessor.
            self.unreachable_drop_points.extend([
                UnitDropPoint::BranchExit { control, branch: 0 },
                UnitDropPoint::BranchExit { control, branch: 1 },
            ]);
            return LogicalLeft::Required(RequiredLeft::RightMustDiverge);
        }
        let edges = LogicalEdges {
            middle: self.body.block(),
            skip: self.body.block(),
            rhs_branch,
        };
        let ordinary = self.inputs.constant_owned.is_none();
        if ordinary && self.inputs.typed.ordinary_rhs_bypassed(control) {
            LogicalLeft::Required(RequiredLeft::Join(edges, edges.skip))
        } else if ordinary && self.inputs.typed.ordinary_rhs_required(control) {
            LogicalLeft::Required(RequiredLeft::Join(edges, edges.middle))
        } else {
            LogicalLeft::Branch(edges, left_views)
        }
    }

    fn finish_required_value(
        &mut self,
        condition: LogicalCondition,
        action: RequiredLeft,
        loan_depth: usize,
        result: Lowered,
        pending: &mut Vec<ResumeCondition>,
    ) -> Result<Option<ConditionInput>, LoweringError> {
        let result = self.finish_expression_inner(loan_depth, result);
        let result = self.finish_expression(condition.left, result)?;
        let continues = match result {
            Lowered::Value(_) => true,
            Lowered::Diverged => false,
            Lowered::Unit => {
                return Err(error(
                    LoweringErrorKind::MissingFact,
                    self.span(condition.left),
                ));
            }
        };
        self.finish_required_logical(condition, action, continues, pending)
    }

    fn finish_required_logical(
        &mut self,
        condition: LogicalCondition,
        action: RequiredLeft,
        continues: bool,
        pending: &mut Vec<ResumeCondition>,
    ) -> Result<Option<ConditionInput>, LoweringError> {
        let span = self.span(condition.expression);
        match action {
            RequiredLeft::Jump(target) => {
                if continues {
                    self.goto(target, span)?;
                }
            }
            RequiredLeft::RightCondition => {
                if continues {
                    let views = ConditionViews {
                        ordinary: condition.views.ordinary.only(condition.and),
                        ..condition.views
                    };
                    return Ok(Some(ConditionInput::operand(
                        condition.right,
                        condition.when_true,
                        condition.when_false,
                        views,
                    )));
                }
            }
            RequiredLeft::RightMustDiverge => {
                if !continues {
                    self.unreachable_drop_scopes
                        .push(self.span(condition.right));
                } else if self.required_condition_operand(condition.right)?.is_some() {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
            }
            RequiredLeft::Join(edges, target) => {
                if continues {
                    self.goto(target, span)?;
                }
                return self.prepare_logical_rhs(condition, edges, pending);
            }
        }
        Ok(None)
    }

    fn prepare_logical_rhs(
        &mut self,
        condition: LogicalCondition,
        edges: LogicalEdges,
        pending: &mut Vec<ResumeCondition>,
    ) -> Result<Option<ConditionInput>, LoweringError> {
        let LogicalEdges {
            middle,
            skip,
            rhs_branch,
        } = edges;
        let LogicalCondition {
            expression,
            and,
            right,
            when_true,
            when_false,
            views,
            ..
        } = condition;
        let span = self.span(expression);
        let control = self.unit(expression);
        let carry_ordinary = views.ordinary.allows(and);
        let carry_views = carry_ordinary || views.borrowed.allows(and);
        let evaluated_target = if and { when_true } else { when_false };
        let carrying_target = carry_views.then_some(evaluated_target);
        let join_requested = views.borrowed.allows(!and);
        // The plain branch that selects between the right operand and the skip edge is the
        // short circuit's own control transfer.
        for block in &mut self.body.blocks {
            if let Some((
                RTerm::Branch {
                    when_true,
                    when_false,
                    ..
                },
                origin,
            )) = &mut block.terminator
                && ((and && *when_true == middle && *when_false == skip)
                    || (!and && *when_true == skip && *when_false == middle))
            {
                *origin = span;
            }
        }
        let skip_target = if and { when_false } else { when_true };
        let skip_point = UnitDropPoint::BranchExit {
            control,
            branch: 1 - rhs_branch,
        };
        let rhs_point = UnitDropPoint::BranchExit {
            control,
            branch: rhs_branch,
        };
        let skipped = self.collect_drops(skip_point);
        let outer_temporaries = self.temporaries.clone();
        let outer_loans = self.pending_call_loans.clone();
        let outer_ranges = self.short_ranges.clone();
        let outer_views = self.active_views.clone();
        let mut skip_state = None;
        let mut skip_bridge = None;
        if self.body.blocks[skip.0].has_predecessor {
            let mark = self.enter(skip);
            self.sync_dead();
            let pre_skip_dead = self.dead.clone();
            self.emit_drops(&skipped)?;
            self.finish_drops(&skipped);
            self.conditional_owner_edge(
                UnitConditionalOwnerEdge::Branch {
                    control,
                    branch: 1 - rhs_branch,
                },
                span,
            )?;
            if join_requested
                && self.active_views[mark.min(self.active_views.len())..]
                    .iter()
                    .any(|view| self.shared_nullable_proof(view))
            {
                skip_bridge = Some(self.body.block());
            }
            let target = skip_bridge.unwrap_or(skip_target);
            if skip_bridge.is_some() {
                self.route_borrowed_proofs(mark, target, span)?;
            } else {
                self.route_views(mark, target, None, true, span)?;
            }
            self.goto(target, span)?;
            skip_state = Some((
                pre_skip_dead,
                self.temporaries.clone(),
                self.active_views.clone(),
            ));
        } else {
            self.unreachable_drop_points.push(skip_point);
        }

        if !self.body.blocks[middle.0].has_predecessor {
            self.unreachable_drop_scopes.push(self.span(right));
            self.unreachable_drop_points.push(rhs_point);
            if let Some(bridge) = skip_bridge {
                self.join_short_circuit_proofs(bridge, None, skip_target, span)?;
            }
            return Ok(None);
        }
        if let Some((pre_skip_dead, _, _)) = &skip_state {
            self.dead.clone_from(pre_skip_dead);
            self.dead_block = Some(middle);
            self.entry_dead
                .entry(middle)
                .or_default()
                .extend(self.dead.iter().copied());
        }
        self.temporaries = outer_temporaries;
        self.active_views = outer_views;
        let mark = self.enter(middle);
        let inherited: Vec<_> = self.active_views[..mark]
            .iter()
            .map(|view| view.slot)
            .collect();
        let evaluated_true = self.body.block();
        let evaluated_false = self.body.block();
        let carry_bypass = join_requested && (skip_bridge.is_some() || skip_state.is_none());
        let right_views = ConditionViews {
            ordinary: views.ordinary.only(and),
            borrowed: match (carry_views, carry_bypass) {
                (true, true) => ProofEdges::Both,
                (true, false) => ProofEdges::edge(and),
                (false, true) => ProofEdges::edge(!and),
                (false, false) => ProofEdges::Neither,
            },
        };
        pending.push(ResumeCondition::Right(Box::new(LogicalRhs {
            condition,
            skip,
            rhs_point,
            outer_loans,
            outer_ranges,
            skip_state,
            skip_bridge,
            inherited,
            evaluated_true,
            evaluated_false,
            carrying_target,
            carry_ordinary,
            carry_bypass,
        })));
        Ok(Some(ConditionInput::operand(
            right,
            evaluated_true,
            evaluated_false,
            right_views,
        )))
    }

    fn finish_logical_rhs(&mut self, rhs: LogicalRhs) -> Result<(), LoweringError> {
        let LogicalRhs {
            condition,
            skip,
            rhs_point,
            outer_loans,
            outer_ranges,
            skip_state,
            skip_bridge,
            inherited,
            evaluated_true,
            evaluated_false,
            carrying_target,
            carry_ordinary,
            carry_bypass,
        } = rhs;
        let LogicalCondition {
            expression,
            and,
            when_true,
            when_false,
            ..
        } = condition;
        let span = self.span(expression);
        let skip_target = if and { when_false } else { when_true };
        let mark = self
            .active_views
            .iter()
            .take_while(|view| inherited.contains(&view.slot))
            .count();
        let left_views: Vec<_> = self.active_views.drain(mark..).collect();
        let evaluated = self.collect_drops(rhs_point);
        let inherited_views = self.active_views.clone();
        let mut evaluated_edges = Vec::with_capacity(2);
        let mut evaluated_bridge = None;
        for (path, target) in [(evaluated_true, when_true), (evaluated_false, when_false)] {
            if !self.body.blocks[path.0].has_predecessor {
                continue;
            }
            evaluated_edges.push(path);
            self.active_views.clone_from(&inherited_views);
            let mark = self.active_views.len();
            self.active_views.extend(left_views.iter().copied());
            let _ = self.enter(path);
            self.emit_drops(&evaluated)?;
            if let Some(edge) = UnitConditionalOwnerEdge::at(rhs_point) {
                self.conditional_owner_edge(edge, span)?;
            }
            if carry_bypass && target == skip_target {
                if skip_bridge.is_some() {
                    evaluated_bridge = Some(self.body.block());
                }
                let target = evaluated_bridge.unwrap_or(target);
                self.route_borrowed_proofs(mark, target, span)?;
                self.goto(target, span)?;
            } else {
                self.route_views(mark, target, carrying_target, carry_ordinary, span)?;
                self.goto(target, span)?;
            }
        }
        if !evaluated_edges.is_empty() {
            self.finish_drops(&evaluated);
            if let Some((_, skipped, skipped_views)) = &skip_state {
                self.join_conditional_rc_temporaries(skip, skipped, &evaluated_edges, span)?;
                let skips_only =
                    !evaluated_edges.contains(&if and { evaluated_false } else { evaluated_true });
                for view in skipped_views.iter().rev() {
                    let owned_if =
                        view.when_scope.is_none() && self.bindings.contains_key(&view.symbol);
                    if (!owned_if && self.inout_loan(view.symbol).is_none())
                        || self.active_views.iter().any(|rhs| rhs.slot == view.slot)
                    {
                        continue;
                    }
                    if skips_only {
                        self.pending_views.push(View {
                            target: skip_bridge.unwrap_or(skip_target),
                            ..*view
                        });
                    } else {
                        // The RHS invalidated this proof. Its skipped predecessor still owns it.
                        // 视图先归还，它所依赖的独占借用再借用随后归还。
                        let parents = self.view_parents.get(&view.slot).cloned();
                        for loan in [view.slot].into_iter().chain(parents.into_iter().flatten()) {
                            self.body.blocks[skip.0].statements.push(RStmt {
                                loop_tag: None,
                                fresh_loop_tag: None,
                                loan_tag: None,
                                op: ROp::BorrowEnd { loan },
                                results: Vec::new(),
                                span,
                            });
                        }
                    }
                }
            }
        } else {
            self.unreachable_drop_points.push(rhs_point);
            if let Some((_, temporaries, views)) = skip_state {
                // An exit on the evaluated edge does not consume the skipped edge's state.
                self.temporaries = temporaries;
                self.pending_call_loans = outer_loans;
                self.short_ranges = outer_ranges;
                self.active_views = views;
            }
        }
        if let Some(bridge) = skip_bridge {
            self.join_short_circuit_proofs(bridge, evaluated_bridge, skip_target, span)?;
        }
        Ok(())
    }

    /// Expose the same cleanup slot on every normal result edge of the short circuit.
    fn join_conditional_rc_temporaries(
        &mut self,
        skip: BlockRef,
        skipped: &BTreeMap<UnitExpressionId, Slot>,
        evaluated_edges: &[BlockRef],
        span: Span,
    ) -> Result<(), LoweringError> {
        let additions = self
            .temporaries
            .iter()
            .filter_map(|(&id, &slot)| {
                (self.conditional_temporary_ids.contains(&id) && !skipped.contains_key(&id))
                    .then_some((id, slot))
            })
            .collect::<Vec<_>>();
        for (id, slot) in additions {
            let EntityType::Value(ty) = self.body.slots[slot.0] else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            let (nullable, present) = match self.types.ssa_types.get(ty.index()) {
                Some(SsaTypeKind::NullableHandle { .. }) => (ty, ROp::Alias { source: slot }),
                Some(SsaTypeKind::SharedOwner { .. }) => {
                    let index = self
                        .types
                        .ssa_types
                        .iter()
                        .position(|kind| kind == &SsaTypeKind::NullableHandle { inner: ty })
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    let nullable = SsaTypeId {
                        module: ty.module(),
                        index,
                    };
                    (
                        nullable,
                        ROp::NullableWrap {
                            nullable,
                            owner: slot,
                        },
                    )
                }
                _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
            };
            let joined = self.body.slot(EntityType::Value(nullable));
            // The edge terminators and their receipt links are already fixed. These
            // assignments form the new SSA column immediately before each terminator.
            for (block, op) in std::iter::once((skip, ROp::NullableNull { nullable })).chain(
                evaluated_edges
                    .iter()
                    .map(|&block| (block, present.clone())),
            ) {
                self.body.blocks[block.0].statements.push(RStmt {
                    loop_tag: None,
                    fresh_loop_tag: None,
                    loan_tag: None,
                    op,
                    results: vec![joined],
                    span,
                });
            }
            self.temporaries.insert(id, joined);
        }
        Ok(())
    }

    pub(super) fn shared_nullable_proof(&self, view: &View) -> bool {
        view.when_scope.is_none()
            && self.borrowed.contains_key(&view.symbol)
            && matches!(
                self.body.slots[view.slot.0],
                EntityType::Loan { kind: LoanKind::Shared, target }
                    if matches!(
                        self.types.ssa_types.get(target.index()),
                        Some(SsaTypeKind::StringOwner | SsaTypeKind::SharedOwner { .. })
                    ) || self.inputs.borrowed_nullable_class_inner(view.symbol)
                        .or_else(|| self.inputs.borrowed_nullable_inline_inner(view.symbol))
                        .is_some_and(|inner| self.ssa_type(inner, self.inputs.span).ok() == Some(target))
            )
    }

    fn route_borrowed_proofs(
        &mut self,
        mark: usize,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let mark = mark.min(self.active_views.len());
        let views: Vec<_> = self.active_views.drain(mark..).collect();
        for view in views.into_iter().rev() {
            if self.shared_nullable_proof(&view) {
                self.pending_views.push(View { target, ..view });
            } else {
                self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
            }
        }
        Ok(())
    }

    fn join_short_circuit_proofs(
        &mut self,
        skipped: BlockRef,
        evaluated: Option<BlockRef>,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let outer = std::mem::take(&mut self.active_views);
        let mut predecessors = Vec::new();
        for block in std::iter::once(skipped).chain(evaluated) {
            self.enter(block);
            self.sync_dead();
            predecessors.push(PredecessorBranch {
                block,
                views: std::mem::take(&mut self.active_views),
                dead: self.dead.clone(),
                this_dead: self.this_dead,
            });
        }
        self.coalesce_borrowed_proofs(&mut predecessors, span)?;
        self.join_views(predecessors, target, span)?;
        let joined = std::mem::replace(&mut self.active_views, outer);
        self.pending_views
            .extend(joined.into_iter().map(|view| View { target, ..view }));
        self.block = None;
        Ok(())
    }

    /// Give proofs of the same borrowed source a common slot before the regular
    /// join retires predecessor-local proofs and passes live slots as block arguments.
    pub(in crate::ssa::refine::build) fn coalesce_borrowed_proofs(
        &mut self,
        predecessors: &mut [PredecessorBranch],
        span: Span,
    ) -> Result<(), LoweringError> {
        let [first, _, ..] = predecessors else {
            return Ok(());
        };
        let mut bindings = BTreeMap::new();
        for view in &first.views {
            // 从独占借用再借出的视图各有自己的上级，不合并；汇合处归还，之后的读取重新判空。
            if self.shared_nullable_proof(view) && !self.view_parents.contains_key(&view.slot) {
                bindings.insert(
                    (view.symbol, view.borrowed_source),
                    self.body.slots[view.slot.0],
                );
            }
        }
        for ((symbol, source), ty) in bindings {
            // An inherited proof keeps its slot across nested controls and loop exits.
            if predecessors[0].views.iter().any(|view| {
                view.symbol == symbol
                    && view.borrowed_source == source
                    && self.shared_nullable_proof(view)
                    && predecessors[1..]
                        .iter()
                        .all(|pred| pred.views.iter().any(|other| other.slot == view.slot))
            }) {
                continue;
            }
            let found = predecessors
                .iter()
                .map(|pred| {
                    pred.views.iter().rposition(|view| {
                        view.symbol == symbol
                            && view.borrowed_source == source
                            && self.body.slots[view.slot.0] == ty
                            && self.shared_nullable_proof(view)
                    })
                })
                .collect::<Option<Vec<_>>>();
            let Some(found) = found else { continue };
            let joined = self.body.slot(ty);
            for (pred, position) in predecessors.iter_mut().zip(found) {
                self.block = Some(pred.block);
                self.dead.clone_from(&pred.dead);
                self.this_dead = pred.this_dead;
                self.dead_block = self.block;
                let view = &mut pred.views[position];
                self.push(ROp::Alias { source: view.slot }, vec![joined], span)?;
                view.slot = joined;
            }
        }
        Ok(())
    }

    /// Continue views above `mark` on the selected outgoing edge, or end them.
    fn route_views(
        &mut self,
        mark: usize,
        target: BlockRef,
        carrying_target: Option<BlockRef>,
        carry_ordinary: bool,
        span: lang_frontend::source::Span,
    ) -> Result<(), LoweringError> {
        let mark = mark.min(self.active_views.len());
        let views: Vec<_> = self.active_views.drain(mark..).collect();
        if Some(target) == carrying_target {
            let (carried, ended): (Vec<_>, Vec<_>) = views
                .into_iter()
                .partition(|view| carry_ordinary || view.borrowed_source.is_some());
            self.pending_views
                .extend(carried.into_iter().map(|view| View { target, ..view }));
            for view in ended.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
            }
            return Ok(());
        }
        for view in views.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
        }
        Ok(())
    }
}
