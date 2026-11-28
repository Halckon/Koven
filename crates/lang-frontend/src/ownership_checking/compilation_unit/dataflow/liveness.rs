//! Closure loan 与后续 drop planner 共享的 source-qualified 活跃性。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::UnitSymbolId,
    parser::{
        AssignmentOperator, Expression, FunctionBody, FunctionForm, Item, Statement, StringPart,
        WhenCondition,
    },
    type_checking::{DestructuringMode, UnitExpressionId, UnitStatementId},
};

use super::super::constant::UnitShortCircuitRhs;
use super::{Checker, ExpressionUse, OwnershipCheckingError, UnitCallArgumentOwnershipKind};

type LiveSet = BTreeSet<UnitSymbolId>;

#[derive(Default)]
pub(super) struct Liveness {
    pub(super) expression_after: Vec<LiveSet>,
    pub(super) if_branch_live_in: BTreeMap<usize, [LiveSet; 2]>,
    pub(super) when_entry_live_in: BTreeMap<(usize, usize), LiveSet>,
    pub(super) statement_after: Vec<LiveSet>,
    pub(super) skipped_functions: BTreeSet<usize>,
    pub(super) function_live_in: BTreeMap<usize, LiveSet>,
    pub(super) lambda_live_in: BTreeMap<usize, LiveSet>,
    pub(super) deferred: Vec<UnitExpressionId>,
}

struct Builder<'a, 'checker> {
    checker: &'a Checker<'checker>,
    expression_after: Vec<LiveSet>,
    if_branch_live_in: BTreeMap<usize, [LiveSet; 2]>,
    when_entry_live_in: BTreeMap<(usize, usize), LiveSet>,
    statement_after: Vec<LiveSet>,
    loop_stack: Vec<(LiveSet, LiveSet)>,
    index_roots: Vec<UnitSymbolId>,
    skipped_functions: BTreeSet<usize>,
    function_live_in: BTreeMap<usize, LiveSet>,
    lambda_live_in: BTreeMap<usize, LiveSet>,
    deferred: Vec<UnitExpressionId>,
}

pub(super) fn build(
    checker: &Checker<'_>,
    reachable_only: bool,
) -> Result<Liveness, OwnershipCheckingError> {
    let mut builder = Builder {
        checker,
        expression_after: vec![LiveSet::new(); checker.parsed.ast().expressions().len()],
        if_branch_live_in: BTreeMap::new(),
        when_entry_live_in: BTreeMap::new(),
        statement_after: vec![LiveSet::new(); checker.parsed.ast().statements().len()],
        loop_stack: Vec::new(),
        index_roots: Vec::new(),
        skipped_functions: BTreeSet::new(),
        function_live_in: BTreeMap::new(),
        lambda_live_in: BTreeMap::new(),
        deferred: Vec::new(),
    };
    for &root in checker.parsed.roots() {
        builder.item(root)?;
    }
    for (expression, node) in checker.parsed.ast().expressions().iter() {
        if let Expression::Lambda { body, .. } = node.payload()
            && (!reachable_only
                || checker
                    .visited_lambdas
                    .contains(&checker.unit_expression(expression)))
        {
            let live_in = builder.statement(*body, LiveSet::new())?;
            builder.lambda_live_in.insert(expression.index(), live_in);
        }
    }
    Ok(Liveness {
        expression_after: builder.expression_after,
        if_branch_live_in: builder.if_branch_live_in,
        when_entry_live_in: builder.when_entry_live_in,
        statement_after: builder.statement_after,
        skipped_functions: builder.skipped_functions,
        function_live_in: builder.function_live_in,
        lambda_live_in: builder.lambda_live_in,
        deferred: builder.deferred,
    })
}

impl Checker<'_> {
    pub(super) fn run(&mut self) -> Result<super::drop_planner::Analysis, OwnershipCheckingError> {
        for (item, _) in self.parsed.ast().items().iter() {
            self.collect_mutability(item)?;
        }
        if !self.constant_control {
            self.same_backing_ranges = self.same_backing_candidates();
        }
        let liveness = build(self, false)?;
        self.expression_live_after = liveness.expression_after;
        self.if_branch_live_in = liveness.if_branch_live_in;
        self.when_entry_live_in = liveness.when_entry_live_in;
        self.statement_live_after = liveness.statement_after;
        if let Err(error) = self.check_roots_before_drop_planning() {
            self.receiver_activations.clear();
            return Err(error);
        }
        self.plan_checked_roots()
    }

    // Do not keep Planner result/receipt slots live during recursive
    // ownership traversal. This is the original source-order root loop.
    #[inline(never)]
    fn check_roots_before_drop_planning(&mut self) -> Result<(), OwnershipCheckingError> {
        for &root in self.parsed.roots() {
            self.active_same_backing_item = Some(crate::type_checking::UnitItemId::new(
                self.source_unit,
                root,
            ));
            let checked = self.check_item(root, super::State::default());
            self.active_same_backing_item = None;
            checked?;
        }
        Ok(())
    }

    #[inline(never)]
    fn plan_checked_roots(
        &mut self,
    ) -> Result<super::drop_planner::Analysis, OwnershipCheckingError> {
        let marker_obstruction = self.hold_nested_shared_obstruction();
        let (mut obstruction, mut rotating, mut direct_obstruction) = (None, None, None);
        let result = (|| {
            let named = if self.test_state.conditional_break_requested {
                super::conditional_break::plan(self)?
            } else {
                None
            };
            if named.is_none() {
                obstruction = super::finite_mode::hold_obstruction(self);
                if obstruction.is_none() {
                    rotating = super::rotation_candidate::begin_named_plan(self);
                }
            }
            let direct_site = if named.is_none() && obstruction.is_none() && rotating.is_none() {
                let (watch, held) = super::named_direct::begin(self);
                direct_obstruction = held;
                watch
            } else {
                None
            };
            if self.diagnostics.is_empty() && self.typed.has_valid_type_facts() {
                let plan = match (named, direct_site) {
                    (Some(plan), None) => plan,
                    (None, Some(site)) => super::drop_planner::plan_direct(self, site)?,
                    (None, None) => super::drop_planner::plan(self)?,
                    (Some(_), Some(_)) => unreachable!("exclusive named body"),
                };
                if self.veto_nested_borrow_returns(&plan.nested_return_seals)? {
                    return Ok(super::drop_planner::Analysis::default());
                }
                if let Some(missing) =
                    self.conditional_family_mismatch(&plan.conditional_range_seals)
                {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(missing.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "conditional Range custody is not proven on both exits",
                        span,
                    )?;
                    return Ok(super::drop_planner::Analysis::default());
                }
                if plan.deferred.is_empty() && !self.normal_member_receivers.is_empty() {
                    let mut proved = std::collections::BTreeMap::new();
                    for transaction in &plan.borrow_call_transports {
                        if let Some(receiver) = transaction.member_receiver() {
                            let [child, _] = transaction.ended_loans();
                            proved
                                .entry((child.call(), child.argument()))
                                .and_modify(|prior| *prior = None)
                                .or_insert(Some(receiver));
                        }
                    }
                    let missing =
                        self.normal_member_receivers
                            .iter()
                            .find_map(|(key, expected)| {
                                (expected.as_ref().is_none_or(|row| {
                                    proved.get(key).copied().flatten() != Some(row)
                                }))
                                .then_some(key.1)
                            });
                    if let Some(argument) = missing {
                        let span = self
                            .parsed
                            .ast()
                            .expressions()
                            .get(argument.expression())?
                            .span();
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "member borrow result normal retirement is not proven",
                            span,
                        )?;
                        return Ok(super::drop_planner::Analysis::default());
                    }
                }
                if let Some(missing) =
                    self.mismatched_paired_range_retirement(&plan.paired_range_retirements)
                {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(missing.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "paired Range continuation is not proven on both exits",
                        span,
                    )?;
                    return Ok(super::drop_planner::Analysis::default());
                }
                if plan.deferred.is_empty()
                    && plan.return_borrow_retirements.len() != self.return_borrow_candidates.len()
                {
                    let proved = plan
                        .return_borrow_retirements
                        .iter()
                        .map(|fact| (fact.consumer.call(), fact.consumer.argument()))
                        .collect::<std::collections::BTreeSet<_>>();
                    let missing: Vec<_> = self
                        .return_borrow_candidates
                        .keys()
                        .copied()
                        .filter(|key| !proved.contains(key))
                        .collect();
                    for (_, argument) in missing {
                        let span = self
                            .parsed
                            .ast()
                            .expressions()
                            .get(argument.expression())?
                            .span();
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "caller borrow result return retirement is not proven",
                            span,
                        )?;
                    }
                    Ok(super::drop_planner::Analysis::default())
                } else {
                    Ok(plan)
                }
            } else {
                Ok(super::drop_planner::Analysis::default())
            }
        })();
        // These witnesses belong only to this checker/planner pass, including
        // error/deferred results. No raw parallel activation table escapes it.
        if let Some(obstruction) = obstruction {
            let valid = self.diagnostics.is_empty()
                && result
                    .as_ref()
                    .is_ok_and(|plan| plan.deferred.is_empty() && plan.finite_loop.is_some());
            super::finite_mode::finish_obstruction(self, obstruction, valid);
        }
        let result = if let Some(pending) = rotating {
            pending.finish(self, result)
        } else {
            result
        };
        let result = super::named_direct::finish(self, direct_obstruction, result);

        let result = if let Some(exact) = marker_obstruction {
            if let Ok(plan) = &result {
                self.audit_marker_dense_residual(plan);
                self.escrow_marker_reader(
                    &plan.drops,
                    &plan.loan_action_observations,
                    plan.deferred.is_empty(),
                );
            }

            if let Some(request) = &self.nested_shared {
                let mut watch = request.borrow_mut();
                if watch.can_hold_residual() && self.diagnostics.is_empty() && result.is_ok() {
                    watch.hold_residual_diagnostic(exact);
                    self.receiver_activations.clear();
                    return result;
                }
            }
            // No observation-only plan can be published by the ordinary driver.
            self.diagnostics.insert(0, exact);
            result.map(|_| super::drop_planner::Analysis::default())
        } else {
            result
        };
        self.receiver_activations.clear();
        result
    }
}

impl Builder<'_, '_> {
    fn item(&mut self, id: ItemId) -> Result<(), OwnershipCheckingError> {
        match self.checker.parsed.ast().items().get(id)?.payload().clone() {
            Item::Modified { declaration, .. } => self.item(declaration)?,
            Item::Function { form, .. } => {
                let deferred_before = self.deferred.len();
                let live_in = match form {
                    FunctionForm::ImplicitUnitAbsent => LiveSet::new(),
                    FunctionForm::ImplicitUnitBlock(body) => {
                        self.statement(body, LiveSet::new())?
                    }
                    FunctionForm::Explicit { body, .. } => match body {
                        FunctionBody::Absent => LiveSet::new(),
                        FunctionBody::Expression { expression, .. } => self.expression(
                            expression,
                            ExpressionUse::Consume {
                                parameter_span: None,
                            },
                            LiveSet::new(),
                        )?,
                        FunctionBody::Block(body) => self.statement(body, LiveSet::new())?,
                    },
                };
                self.function_live_in.insert(id.index(), live_in);
                if self.deferred.len() != deferred_before {
                    self.skipped_functions.insert(id.index());
                }
            }
            Item::Classifier(classifier) => {
                if let Some(body) = classifier.body {
                    for member in body.members {
                        self.item(member)?;
                    }
                }
            }
            Item::Companion(companion) => {
                for member in companion.body.members {
                    self.item(member)?;
                }
            }
            Item::Deinit { body, .. } => {
                self.statement(body, LiveSet::new())?;
            }
            Item::Error | Item::Variable { .. } | Item::Constant { .. } => {}
        }
        Ok(())
    }

    fn statement(
        &mut self,
        id: StatementId,
        mut live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        live_after.extend(self.index_roots.iter().copied());
        self.statement_after[id.index()] = live_after.clone();
        match self
            .checker
            .parsed
            .ast()
            .statements()
            .get(id)?
            .payload()
            .clone()
        {
            Statement::Error => Ok(live_after),
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => {
                let mut live = live_after;
                for element in elements.into_iter().rev() {
                    live = self.statement(element, live)?;
                }
                Ok(live)
            }
            Statement::LocalVariable { declaration } => {
                let Item::Variable {
                    name, initializer, ..
                } = self
                    .checker
                    .parsed
                    .ast()
                    .items()
                    .get(declaration)?
                    .payload()
                    .clone()
                else {
                    return Ok(live_after);
                };
                let mut live = live_after;
                if let Some(symbol) = self.checker.marker_symbol(name) {
                    live.remove(symbol);
                }
                self.expression(
                    initializer,
                    ExpressionUse::Consume {
                        parameter_span: None,
                    },
                    live,
                )
            }
            Statement::LocalDestructuring { initializer, .. } => {
                let mut live = live_after;
                let usage = if let Some(descriptor) = self
                    .checker
                    .typed
                    .destructuring(UnitStatementId::new(self.checker.source_unit, id))
                {
                    for component in descriptor.components() {
                        live.remove(&component.symbol());
                    }
                    match descriptor.mode() {
                        DestructuringMode::Copy => ExpressionUse::Read,
                        DestructuringMode::Consume => ExpressionUse::Consume {
                            parameter_span: None,
                        },
                    }
                } else {
                    ExpressionUse::Read
                };
                self.expression(initializer, usage, live)
            }
            Statement::Expression { expression } => {
                self.expression(expression, ExpressionUse::Read, live_after)
            }
            Statement::While {
                condition, body, ..
            } => {
                // The condition can kill exit-live values before control reaches either edge.
                let (can_enter, can_skip) = self.checker.ordinary_condition_outcomes(condition);
                let mut header = LiveSet::new();
                loop {
                    self.loop_stack.push((live_after.clone(), header.clone()));
                    let body_in = if can_enter {
                        self.statement(body, header.clone())?
                    } else {
                        LiveSet::new()
                    };
                    self.loop_stack.pop();
                    let mut condition_after = body_in;
                    if can_skip {
                        condition_after.extend(live_after.iter().copied());
                    }
                    let next = self.expression(condition, ExpressionUse::Read, condition_after)?;
                    if next == header {
                        return Ok(next);
                    }
                    header.extend(next);
                }
            }
            Statement::For { source, body, .. } => {
                let bindings = self
                    .checker
                    .typed
                    .diagnostic_sequential_iteration(UnitStatementId::new(
                        self.checker.source_unit,
                        id,
                    ))
                    .map(|plan| plan.binding().symbols().collect::<Vec<_>>())
                    .or_else(|| {
                        self.checker
                            .typed
                            .diagnostic_map_iteration(UnitStatementId::new(
                                self.checker.source_unit,
                                id,
                            ))
                            .map(|plan| plan.bindings().to_vec())
                    })
                    .unwrap_or_default();
                let mut header = live_after.clone();
                loop {
                    self.loop_stack.push((live_after.clone(), header.clone()));
                    let mut body_in = self.statement(body, header.clone())?;
                    self.loop_stack.pop();
                    // Each iteration defines these borrowed values; they are not live before Acquire.
                    for symbol in &bindings {
                        body_in.remove(symbol);
                    }
                    let mut next = live_after.clone();
                    next.extend(body_in);
                    if next == header {
                        return self.expression(source, ExpressionUse::Read, next);
                    }
                    header.extend(next);
                }
            }
            Statement::Loop { body, .. } => {
                // Only break edges reach live_after; the backedge may overwrite those owners.
                let mut header = LiveSet::new();
                loop {
                    self.loop_stack.push((live_after.clone(), header.clone()));
                    let next = self.statement(body, header.clone())?;
                    self.loop_stack.pop();
                    if next == header {
                        return Ok(next);
                    }
                    header.extend(next);
                }
            }
        }
    }

    fn expression(
        &mut self,
        mut id: ExpressionId,
        mut usage: ExpressionUse,
        mut live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        loop {
            live_after.extend(self.index_roots.iter().copied());
            self.expression_after[id.index()] = live_after.clone();
            if self.checker.is_constant_use(id) {
                return Ok(live_after);
            }
            let Some(plan) = self.checker.short_circuit_plan(id)? else {
                return self.expression_inner(id, usage, live_after);
            };
            // Backward transfer visits the RHS first, then advances down the left spine.
            live_after = match plan.rhs {
                UnitShortCircuitRhs::Never => live_after,
                UnitShortCircuitRhs::Always => {
                    self.expression(plan.right.expression(), ExpressionUse::Read, live_after)?
                }
                UnitShortCircuitRhs::Conditional => {
                    let mut live = self.expression(
                        plan.right.expression(),
                        ExpressionUse::Read,
                        live_after.clone(),
                    )?;
                    live.extend(live_after);
                    live
                }
            };
            id = plan.left.expression();
            usage = ExpressionUse::Read;
        }
    }

    fn expression_inner(
        &mut self,
        id: ExpressionId,
        usage: ExpressionUse,
        live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        if let Some(operation) = self
            .checker
            .typed
            .diagnostic_integer_operation(self.checker.unit_expression(id))
        {
            return self.expression(
                operation.receiver().expression(),
                ExpressionUse::Read,
                live_after,
            );
        }
        if let Some(receiver) = self
            .checker
            .typed
            .string_operation(self.checker.unit_expression(id))
            .map(|operation| operation.receiver())
            .or_else(|| {
                self.checker
                    .typed
                    .container_size(self.checker.unit_expression(id))
                    .map(|size| size.receiver())
            })
            .or_else(|| {
                self.checker
                    .typed
                    .map_size(self.checker.unit_expression(id))
                    .map(|size| size.receiver())
            })
        {
            let mut receiver_live = live_after;
            if let Some(place) = self.checker.loan_place(receiver.expression())? {
                receiver_live.insert(place.root());
            }
            return self.expression(receiver.expression(), ExpressionUse::Read, receiver_live);
        }
        if let Some(operation) = self
            .checker
            .typed
            .rc_operation(self.checker.unit_expression(id))
        {
            if operation.receiver().source_unit() != self.checker.source_unit {
                return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                    source_unit: self.checker.source_unit.index(),
                    expression: id.index(),
                });
            }
            if let Some(place) = self.checker.loan_place(operation.receiver().expression())? {
                let mut live = live_after;
                if self.checker.is_move_only_variable(place.root()) {
                    live.insert(place.root());
                }
                return Ok(live);
            }
            return self.expression(
                operation.receiver().expression(),
                ExpressionUse::Read,
                live_after,
            );
        }
        if let Some(descriptor) = self
            .checker
            .construction_descriptors
            .get(&self.checker.unit_expression(id))
            .cloned()
        {
            let mut arguments = descriptor.arguments().to_vec();
            arguments.sort_by_key(|argument| argument.evaluation_index());
            let terminating = arguments
                .iter()
                .position(|argument| self.checker.is_nothing_expression(argument.argument()));
            let evaluated = terminating.map_or(arguments.len(), |index| index + 1);
            let mut live = if terminating.is_some() {
                LiveSet::new()
            } else {
                live_after
            };
            for argument in arguments[..evaluated].iter().rev() {
                live = self.expression(
                    argument.argument().expression(),
                    ExpressionUse::Consume {
                        parameter_span: None,
                    },
                    live,
                )?;
            }
            return Ok(live);
        }
        let node = self.checker.parsed.ast().expressions().get(id)?;
        match node.payload().clone() {
            Expression::Error
            | Expression::This
            | Expression::Literal(_)
            | Expression::SuperMember { .. } => Ok(live_after),
            Expression::Name => {
                let mut live = live_after;
                if let Some(symbol) = self.checker.reference_symbol(node.span())
                    && self.checker.is_move_only_variable(symbol)
                {
                    live.insert(symbol);
                }
                Ok(live)
            }
            Expression::Group { expression } => self.expression(expression, usage, live_after),
            Expression::String { parts } => {
                let mut live = live_after;
                for part in parts.into_iter().rev() {
                    if let StringPart::Interpolation { expression, .. } = part {
                        live = self.expression(expression, ExpressionUse::Read, live)?;
                    }
                }
                Ok(live)
            }
            Expression::Lambda { .. } => {
                let mut live = live_after;
                for capture in self.checker.captures_of(id) {
                    if let crate::ownership_checking::UnitClosureCaptureSource::Symbol(symbol) =
                        capture.source()
                    {
                        live.insert(symbol);
                    }
                }
                Ok(live)
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let (reaches_then, reaches_else) =
                    self.checker.ordinary_condition_outcomes(condition);
                let then_live = if reaches_then {
                    self.statement(then_branch, live_after.clone())?
                } else {
                    LiveSet::new()
                };
                let else_live = if !reaches_else {
                    LiveSet::new()
                } else if let Some(else_branch) = else_branch {
                    self.statement(else_branch, live_after)?
                } else {
                    live_after
                };
                let branches = then_live.union(&else_live).copied().collect();
                self.if_branch_live_in
                    .insert(id.index(), [then_live, else_live]);
                self.expression(condition, ExpressionUse::Read, branches)
            }
            Expression::When {
                subject, entries, ..
            } => {
                // An implicit String comparison reads the subject after each candidate.
                let string_subject = if let Some(subject) = subject
                    && self
                        .checker
                        .typed
                        .expression_type(self.checker.unit_expression(subject))
                        .and_then(|ty| self.checker.typed.types().get(ty))
                        == Some(&crate::type_checking::UnitTypeKind::Builtin(
                            crate::type_checking::BuiltinType::String,
                        )) {
                    let mut subject = subject;
                    while let Expression::Group { expression } = self
                        .checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(subject)?
                        .payload()
                    {
                        subject = *expression;
                    }
                    let node = self.checker.parsed.ast().expressions().get(subject)?;
                    if matches!(node.payload(), Expression::Name) {
                        self.checker
                            .reference_symbol(node.span())
                            .filter(|&symbol| self.checker.is_move_only_variable(symbol))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let control = self.checker.unit_expression(id);
                let closed_after = self.checker.typed.when_closed_after(control);
                let entry_count = closed_after.unwrap_or(entries.len());
                let mut live = if closed_after.is_some() {
                    LiveSet::new()
                } else {
                    live_after.clone()
                };
                for (index, entry) in entries.into_iter().take(entry_count).enumerate().rev() {
                    let body = self.statement(entry.body, live_after.clone())?;
                    if entry.else_span.is_some() {
                        live = body.clone();
                    }
                    let selector_count = self
                        .checker
                        .typed
                        .when_final_selector_count(control, index)
                        .unwrap_or(entry.conditions.len());
                    for condition in entry.conditions.into_iter().take(selector_count).rev() {
                        // Only this selector's normal exits can match the body or try the next one.
                        if let WhenCondition::Expression(expression)
                        | WhenCondition::Contains { expression, .. } = condition
                        {
                            let (can_match, can_miss) = if subject.is_none() {
                                self.checker.ordinary_condition_outcomes(expression)
                            } else {
                                (true, true)
                            };
                            if !can_miss {
                                live.clear();
                            }
                            if can_match {
                                live.extend(body.iter().copied());
                            }
                            live.extend(string_subject);
                            live = self.expression(expression, ExpressionUse::Read, live)?;
                        } else {
                            live.extend(body.iter().copied());
                        }
                    }
                    self.when_entry_live_in.insert((id.index(), index), body);
                }
                if let Some(subject) = subject {
                    self.expression(subject, ExpressionUse::Read, live)
                } else {
                    Ok(live)
                }
            }
            Expression::Return { value, .. } => {
                if let Some(value) = value {
                    self.expression(
                        value,
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                        LiveSet::new(),
                    )
                } else {
                    Ok(self.index_roots.iter().copied().collect())
                }
            }
            Expression::Break { .. } => {
                let continuation = self
                    .loop_stack
                    .last()
                    .map(|context| context.0.clone())
                    .unwrap_or_default();
                // ControlTransfer cleanup observes the target, not lexical fallthrough.
                self.expression_after[id.index()] = continuation.clone();
                Ok(continuation
                    .into_iter()
                    .chain(self.index_roots.iter().copied())
                    .collect())
            }
            Expression::Continue { .. } => {
                let continuation = self
                    .loop_stack
                    .last()
                    .map(|context| context.1.clone())
                    .unwrap_or_default();
                self.expression_after[id.index()] = continuation.clone();
                Ok(continuation
                    .into_iter()
                    .chain(self.index_roots.iter().copied())
                    .collect())
            }
            Expression::NonNullAssert { operand, .. } => self.expression(
                operand,
                ExpressionUse::Consume {
                    parameter_span: None,
                },
                live_after,
            ),
            Expression::Prefix { operand, .. }
            | Expression::Cast {
                expression: operand,
                ..
            }
            | Expression::TypeTest {
                expression: operand,
                ..
            }
            | Expression::Propagate { value: operand, .. } => {
                self.expression(operand, ExpressionUse::Read, live_after)
            }
            Expression::Binary {
                left,
                operator: crate::parser::BinaryOperator::Elvis,
                right,
                ..
            } if let Some(selection) = self.checker.elvis_selection(id, left)? => {
                let mut live = self.expression(right, selection.rhs_use(), live_after.clone())?;
                if selection.may_skip_rhs() {
                    live.extend(live_after);
                }
                self.expression(left, ExpressionUse::Read, live)
            }
            Expression::Binary { left, right, .. } => {
                let live = self.expression(right, ExpressionUse::Read, live_after)?;
                self.expression(left, ExpressionUse::Read, live)
            }
            Expression::Assignment {
                target,
                operator,
                value,
                ..
            } => {
                if let Some(descriptor) = self
                    .checker
                    .typed
                    .map_put(self.checker.unit_expression(target))
                {
                    let live = self.expression(
                        descriptor.value().expression(),
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                        live_after,
                    )?;
                    let live = self.expression(
                        descriptor.key().expression(),
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                        live,
                    )?;
                    return self.expression(
                        descriptor.receiver().expression(),
                        ExpressionUse::Read,
                        live,
                    );
                }
                if let Some(descriptor) = self.checker.element_place_descriptor(target)? {
                    let live = self.expression(
                        value,
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                        live_after,
                    )?;
                    if descriptor.index().source_unit() != self.checker.source_unit
                        || descriptor.receiver().source_unit() != self.checker.source_unit
                    {
                        return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                            source_unit: self.checker.source_unit.index(),
                            expression: target.index(),
                        });
                    }
                    let live = self.expression(
                        descriptor.index().expression(),
                        ExpressionUse::Read,
                        live,
                    )?;
                    return self.expression(
                        descriptor.receiver().expression(),
                        ExpressionUse::Read,
                        live,
                    );
                }
                let mut live = live_after;
                if operator == AssignmentOperator::Assign
                    && let Some(place) = self.checker.place(target)?
                    && place.fields().is_empty()
                    && place.element().is_none()
                {
                    live.remove(&place.root());
                }
                live = self.expression(
                    value,
                    ExpressionUse::Consume {
                        parameter_span: None,
                    },
                    live,
                )?;
                if operator == AssignmentOperator::Assign {
                    Ok(live)
                } else {
                    self.expression(target, ExpressionUse::Read, live)
                }
            }
            Expression::Member { receiver, .. } => {
                if let Some(place) = self.checker.place(id)? {
                    let mut live = live_after;
                    if self.checker.is_move_only_variable(place.root()) {
                        live.insert(place.root());
                    }
                    Ok(live)
                } else {
                    if self
                        .checker
                        .typed
                        .aggregate_projection(self.checker.unit_expression(id))
                        .is_some()
                        && self.checker.element_place_descriptor(receiver)?.is_some()
                    {
                        let expression = self.checker.unit_expression(id);
                        if !self.deferred.contains(&expression) {
                            self.deferred.push(expression);
                        }
                    }
                    self.expression(receiver, ExpressionUse::Read, live_after)
                }
            }
            Expression::Call {
                callee, arguments, ..
            } => {
                let contracts = self
                    .checker
                    .contracts_by_call
                    .get(&self.checker.unit_expression(id));
                let mut live = live_after;
                for (index, argument) in arguments.into_iter().enumerate().rev() {
                    let argument_usage = if contracts
                        .and_then(|contracts| contracts.get(index))
                        .is_some_and(|contract| {
                            contract.kind() == UnitCallArgumentOwnershipKind::Value
                        }) {
                        ExpressionUse::Consume {
                            parameter_span: None,
                        }
                    } else {
                        ExpressionUse::Read
                    };
                    live = self.expression(argument.value, argument_usage, live)?;
                }
                let receiver = self
                    .checker
                    .receiver_contracts_by_call
                    .get(&self.checker.unit_expression(id))
                    .copied();
                match receiver.map(|contract| (contract.source(), contract.kind())) {
                    Some((
                        crate::type_checking::UnitCallReceiverOrigin::Expression(receiver),
                        kind,
                    )) => {
                        let usage = if kind == UnitCallArgumentOwnershipKind::Value {
                            ExpressionUse::Consume {
                                parameter_span: None,
                            }
                        } else {
                            ExpressionUse::Read
                        };
                        self.expression(receiver.expression(), usage, live)
                    }
                    Some((crate::type_checking::UnitCallReceiverOrigin::ImplicitThis(_), _)) => {
                        Ok(live)
                    }
                    None => self.expression(callee, ExpressionUse::Read, live),
                }
            }
            Expression::Index { receiver, index } => {
                let outer_roots = self.index_roots.len();
                if self.checker.element_place_descriptor(id)?.is_some()
                    && let Some(place) = self.checker.place(id)?
                {
                    // The actual element access follows index evaluation.
                    self.index_roots.push(place.root());
                }
                let live = self.expression(index, ExpressionUse::Read, live_after);
                self.index_roots.truncate(outer_roots);
                self.expression(receiver, ExpressionUse::Read, live?)
            }
            Expression::CallableReference { receiver, .. } => {
                if let Some(receiver) = receiver {
                    self.expression(receiver, ExpressionUse::Read, live_after)
                } else {
                    Ok(live_after)
                }
            }
        }
    }
}
