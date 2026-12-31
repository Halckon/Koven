//! Assignment cleanup preserves the old owner through the RHS and transfers its replacement.

use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::{AssignmentOperator, Expression, Statement},
    type_checking::{Copyability, UnitAggregateProjectionKind, UnitExpressionId},
};

use super::{
    DropExpressionUse, DropPlanner, OwnedValue, OwnershipCheckingError, PlannerDropFact,
    PlannerDropPoint, PlannerDropTarget, ValueState,
};

impl DropPlanner<'_, '_> {
    // On both edges a simple Boolean selection names the same current closure.
    // Do not confuse two different bindings of the same lambda with that identity.
    fn reselected_closure(
        &self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<Option<(ExpressionId, UnitSymbolId)>, OwnershipCheckingError> {
        let ast = self.checker.parsed.ast();
        let mut expression = expression;
        let (condition, then_branch, else_branch) = loop {
            match ast.expressions().get(expression)?.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::If {
                    condition,
                    then_branch,
                    else_branch: Some(other),
                    ..
                } => break (*condition, *then_branch, *other),
                _ => return Ok(None),
            }
        };
        if !matches!(
            ast.expressions().get(condition)?.payload(),
            Expression::Name
        ) || !self
            .checker
            .typed
            .expression_type(self.checker.unit_expression(condition))
            .is_some_and(|ty| {
                matches!(
                    self.checker.typed.types().get(ty),
                    Some(crate::type_checking::UnitTypeKind::Builtin(
                        crate::type_checking::BuiltinType::Boolean
                    ))
                )
            })
        {
            return Ok(None);
        }
        let root = |branch| -> Result<_, OwnershipCheckingError> {
            let Statement::Expression { expression } = ast.statements().get(branch)?.payload()
            else {
                return Ok(None);
            };
            let node = ast.expressions().get(*expression)?;
            Ok(matches!(node.payload(), Expression::Name)
                .then(|| self.checker.reference_symbol(node.span()))
                .flatten())
        };
        let Some(symbol) = root(then_branch)? else {
            return Ok(None);
        };
        Ok((root(else_branch)? == Some(symbol)
            && state.closures.contains_key(&symbol)
            && state.position(symbol).is_some())
        .then_some((expression, symbol)))
    }

    pub(super) fn assignment(
        &mut self,
        id: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        if let Some(root) = self.checker.expression_root_symbol(target)?
            && matches!(
                self.checker.variable_kinds.get(&root),
                Some(crate::parser::VariableKind::BorrowVar(_))
            )
        {
            // 换绑不写存储，也不替换任何 owner；整根 loan 由游标持续持有。
            return self.expression(value, DropExpressionUse::Read, state);
        }
        if self
            .checker
            .typed
            .map_put(self.checker.unit_expression(target))
            .is_some()
        {
            return self.map_assignment(id, target, state);
        }
        // `xs[i].f = v` 与元素替换的求值和容器清理相同，只是旧值为元素里的字段。
        let field = self.checker.proven_element_field(target);
        let element = field.map_or(target, |field| field.element);
        if let Some(descriptor) = self.checker.element_place_descriptor(element)? {
            if !self.expression(
                descriptor.receiver().expression(),
                DropExpressionUse::Place,
                state,
            )? || !self.expression(
                descriptor.index().expression(),
                DropExpressionUse::Read,
                state,
            )? || !self.expression(value, DropExpressionUse::Consume, state)?
            {
                return Ok(false);
            }
            if field.is_some() {
                self.replaced_field(id, target, operator, value)?;
            } else if self.checker.typed.copyability(descriptor.element_type())
                == Copyability::MoveOnly
            {
                self.push_fact(PlannerDropFact::new(
                    PlannerDropPoint::AfterReplacement(id),
                    PlannerDropTarget::ReplacedElement(id),
                    self.checker.parsed.ast().expressions().get(target)?.span(),
                ));
            }
            if let Some(temporary) = self
                .checker
                .temporary_element_owner(element)?
                .map(UnitExpressionId::expression)
            {
                self.push_fact(PlannerDropFact::new(
                    PlannerDropPoint::AfterExpression(id),
                    PlannerDropTarget::Temporary(temporary),
                    self.checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(temporary)?
                        .span(),
                ));
            } else if let Some(place) = self.checker.borrowed_operand_place(element)?
                && !self.liveness.expression_after[id.index()].contains(&place.root())
            {
                self.drop_named_asap(PlannerDropPoint::AfterExpression(id), place.root(), state);
            }
            return Ok(true);
        }
        let root = self
            .checker
            .place(target)?
            .filter(|place| place.is_root())
            .map(|place| place.root());
        let reselected = if operator == AssignmentOperator::Assign && root.is_some() {
            self.reselected_closure(value, state)?
                .filter(|&(_, symbol)| Some(symbol) == root)
                .map(|(selection, _)| selection)
        } else {
            None
        };
        let closure = if operator == AssignmentOperator::Assign {
            self.closure_origin(value, state)?
        } else {
            None
        };
        let closure_asap = self.closure_value_asap(value, state)?;
        if let Some(root) = root {
            state.replacements.push(root);
        }
        let enclosing = std::mem::replace(&mut self.reselected_assignment, reselected);
        let continues = self.expression(value, DropExpressionUse::Consume, state);
        self.reselected_assignment = enclosing;
        if root.is_some() {
            state.replacements.pop();
        }
        if !continues? {
            return Ok(false);
        }
        if reselected.is_some()
            && let Some(root) = root
        {
            // Both evaluated arms leave the same environment in place. Neither
            // replacement cleanup nor capture release runs before the last use.
            if !self.liveness.expression_after[id.index()].contains(&root) {
                self.drop_named_asap(PlannerDropPoint::AfterExpression(id), root, state);
            }
            return Ok(true);
        }
        self.commit_normal_assignment(id, target, operator, value, (closure, closure_asap), state)
    }

    /// 登记被普通 `=` 替换的 MoveOnly 字段旧值；返回本次赋值是否为正常完成的替换。
    fn replaced_field(
        &mut self,
        id: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let assignment = UnitExpressionId::new(self.checker.source_unit, id);
        let assignment_target = UnitExpressionId::new(self.checker.source_unit, target);
        let assignment_value = UnitExpressionId::new(self.checker.source_unit, value);
        let replacement = operator == AssignmentOperator::Assign
            && self
                .checker
                .typed
                .assignment(assignment)
                .is_some_and(|descriptor| {
                    descriptor.expression() == assignment
                        && descriptor.target() == assignment_target
                        && descriptor.value() == assignment_value
                        && descriptor.operator() == AssignmentOperator::Assign
                        && descriptor.falls_through()
                });
        if replacement
            && let Some(projection) = self.checker.typed.aggregate_projection(assignment_target)
            && projection.kind() == UnitAggregateProjectionKind::Field
            && self.checker.typed.copyability(projection.ty()) == Copyability::MoveOnly
        {
            self.push_fact(PlannerDropFact::new(
                PlannerDropPoint::BeforeReplacement(id),
                PlannerDropTarget::ReplacedField {
                    assignment: id,
                    field: projection.field(),
                },
                self.checker.parsed.ast().expressions().get(target)?.span(),
            ));
        }
        Ok(replacement)
    }

    /// The RHS already completed normally; commit without evaluating it again.
    pub(super) fn commit_normal_assignment(
        &mut self,
        id: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        (closure, closure_asap): (Option<ExpressionId>, Option<bool>),
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let assignment = UnitExpressionId::new(self.checker.source_unit, id);
        let assignment_value = UnitExpressionId::new(self.checker.source_unit, value);
        let replacement = self.replaced_field(id, target, operator, value)?;
        if let Some(place) = self.checker.place(target)?
            && place.is_root()
        {
            let symbol = place.root();
            if operator != AssignmentOperator::Assign {
                self.expression(target, DropExpressionUse::Read, state)?;
            }
            if let Some(lambda) = state.lambda
                && self
                    .checker
                    .capture_index
                    .roots
                    .get(&self.checker.unit_expression(lambda))
                    .is_some_and(|roots| roots.contains(&symbol))
            {
                if replacement && self.checker.is_move_only_variable(symbol) {
                    self.push_fact(PlannerDropFact::new(
                        PlannerDropPoint::BeforeReplacement(id),
                        PlannerDropTarget::ReplacedCapture {
                            closure: lambda,
                            assignment: id,
                            symbol,
                        },
                        self.checker.parsed.ast().expressions().get(target)?.span(),
                    ));
                }
                return Ok(true);
            }
            if replacement
                && self.checker.bindings.get(&symbol).is_some_and(|binding| {
                    binding.kind() == crate::ownership_checking::OwnershipBindingKind::Exclusive
                })
                && self
                    .checker
                    .typed
                    .symbol_type(symbol)
                    .is_some_and(|ty| self.checker.typed.copyability(ty) == Copyability::MoveOnly)
            {
                self.push_fact(PlannerDropFact::new(
                    PlannerDropPoint::BeforeReplacement(id),
                    PlannerDropTarget::ReplacedInout {
                        assignment: id,
                        symbol,
                    },
                    self.checker.parsed.ast().expressions().get(target)?.span(),
                ));
                return Ok(true);
            }
            if state.is_conditional(symbol) {
                self.record_conditional_drop(PlannerDropPoint::AfterExpression(value), symbol);
            }
            let old = state.remove_value(symbol);
            let old_closure = state.take_closure(symbol);
            if self.checker.is_move_only_variable(symbol) {
                state.insert(OwnedValue {
                    indexed_generation: None,
                    owner: None,
                    symbol,
                    origin: self.checker.parsed.ast().expressions().get(id)?.span(),
                    declaration: self.checker.symbol_span(symbol)?,
                    scope_depth: old
                        .as_ref()
                        .map(|value| value.scope_depth)
                        .or_else(|| self.binding_depths.get(&symbol).copied())
                        .unwrap_or(self.scope_depth),
                });
                if let Some(closure) = closure {
                    state.closures.insert(symbol, closure);
                    state
                        .closure_asap
                        .insert(symbol, closure_asap == Some(true));
                }
            }
            self.lexical_replacement
                .commit(assignment, old.as_ref(), state, symbol);
            if let Some(active) = &mut self.mixed_break_active {
                active.committed(id, symbol, old.as_ref(), state);
            }
            self.common_backing.begin(
                assignment,
                assignment_value,
                symbol,
                old.as_ref(),
                old_closure,
                state,
            );
            // The replacement can borrow the same source as the old environment.
            // Bind it before old-capture cleanup considers that source's last use.
            let before = self.facts.len();
            let selected = (replacement
                && self
                    .selected_loop
                    .as_ref()
                    .is_some_and(|txn| txn.assignment(id)))
            .then(|| {
                (
                    old.clone(),
                    self.iteration_actions.finite_cleanup_checkpoint(),
                )
            });

            let direct = self
                .direct_exhaustion
                .as_ref()
                .filter(|watch| watch.assignment == assignment)
                .map(|watch| {
                    (
                        watch.roots.map(|root| state.position(root).is_some()),
                        old.as_ref().map(|value| value.origin),
                        self.iteration_actions.finite_cleanup_checkpoint(),
                    )
                });
            self.observe_nullable_commit(
                assignment,
                assignment_value,
                symbol,
                old.is_some(),
                state,
            );
            let nullable_overwrite = self.nullable_overwrite_checkpoint(assignment);
            if let Some(old) = old {
                self.drop_owned_value(
                    PlannerDropPoint::AfterExpression(value),
                    old,
                    old_closure,
                    state,
                );
            }

            if let Some(start) = nullable_overwrite {
                self.observe_nullable_overwrite(assignment, assignment_value, start);
            }

            if let Some((before, old_origin, start)) = direct
                && let Some(watch) = &mut self.direct_exhaustion
            {
                let after = watch.roots.map(|root| state.position(root).is_some());
                let stop = self.iteration_actions.finite_cleanup_checkpoint();
                let rows = self
                    .iteration_actions
                    .exact_cleanup_cut::<3>([&start, &stop], self.checker.source_unit);
                watch.commits.push(super::direct_replacement::CommitCut {
                    old_closure,
                    old_origin,
                    available_before: before,
                    available_after: after,
                    point: PlannerDropPoint::AfterExpression(value)
                        .into_unit(self.checker.source_unit),
                    rows,
                    stop,
                });
            }

            self.observe_marker_commit(assignment, symbol, old_closure, before, state);
            if let Some((prior, start)) = selected {
                self.commit_selected_holder(id, prior.as_ref(), old_closure, start, state);
            }
            self.replacement_choice
                .commit(assignment, state, &self.facts[before..]);
            if self.checker.is_move_only_variable(symbol)
                && !self.liveness.expression_after[id.index()].contains(&symbol)
            {
                self.drop_named_asap(PlannerDropPoint::AfterExpression(id), symbol, state);
            }
        }
        self.complete_root_guard_reset(id, state);
        Ok(true)
    }
}
