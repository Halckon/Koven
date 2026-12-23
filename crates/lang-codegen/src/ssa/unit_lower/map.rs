//! compilation-unit Map 容器操作、赋值与空值比较向 typed SSA 的 lowering。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{AssignmentOperator, BinaryOperator as Operator, Expression},
    source::Span,
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, UnitExpressionId, UnitMapContainsForm,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{
    LoweredValue, UnitExpressionLowerer, lowering_error, resolve_concrete_type,
    scalar::is_integer_builtin, span_key,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    integer::assignment_operator,
    model::{ComparisonOperator, EntityId, EntityType, Operation, Origin, SsaTypeKind, ValueId},
};

fn require_lowered_value(value: LoweredValue, span: Span) -> Result<ValueId, LoweringError> {
    match value {
        LoweredValue::Value(v) => Ok(v),
        _ => Err(lowering_error(LoweringErrorKind::MissingFact, span)),
    }
}

impl UnitExpressionLowerer<'_> {
    pub(super) fn lower_map_expression(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<LoweredValue>, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        if self.typed.map_with_value(id).is_some()
            || self.typed.map_get(id).is_some()
            || self.typed.map_consume(id).is_some()
            || self.typed.map_remove(id).is_some()
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if self.typed.map_construction(id).is_some() {
            return self.lower_map_construction(expression, span).map(Some);
        }
        if self.typed.map_size(id).is_some() {
            return self.lower_map_size(expression, span).map(Some);
        }
        if self.typed.map_contains(id).is_some() {
            return self.lower_map_contains(expression, span).map(Some);
        }
        if self.typed.map_put(id).is_some() {
            return self.lower_map_put(expression, span).map(Some);
        }
        Ok(None)
    }

    fn lower_map_construction(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let descriptor = self
            .typed
            .map_construction(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // SPEC-0968：非空 mapOf 需要把 Pair 拆为键值逐个插入，本层没有该能力。
        if descriptor.entry_type().is_some() {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let map_ty = self.expression_ssa_type(expression, span)?;
        let result_id = self
            .function
            .append_instruction(
                self.block,
                Operation::MapConstruct { map_type: map_ty },
                vec![EntityType::Value(map_ty)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let Some(EntityId::Value(val)) = result_id.1.first().copied() else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        self.emit_drops(UnitDropPoint::CallReturn(id))?;
        Ok(LoweredValue::Value(val))
    }

    fn lower_map_size(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let descriptor = self
            .typed
            .map_size(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // A nullable Map proof view is lowered only by ssa::refine (SPEC-0397).
        if self
            .typed
            .non_null_use(descriptor.receiver())
            .is_some_and(|fact| {
                matches!(
                    self.typed.types().get(fact.declared_type()),
                    Some(UnitTypeKind::Nullable(inner))
                        if matches!(
                            self.typed.types().get(*inner),
                            Some(UnitTypeKind::Intrinsic {
                                constructor: IntrinsicTypeConstructor::Map
                                    | IntrinsicTypeConstructor::MutableMap,
                                ..
                            })
                        )
                )
            })
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let owner = self
            .map_owner_operand(descriptor.receiver().expression(), span)?
            .0;
        let int_ty = self.expression_ssa_type(expression, span)?;
        let result_id = self
            .function
            .append_instruction(
                self.block,
                Operation::MapSize { owner },
                vec![EntityType::Value(int_ty)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let Some(EntityId::Value(val)) = result_id.1.first().copied() else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        self.emit_drops(UnitDropPoint::CallReturn(id))?;
        Ok(LoweredValue::Value(val))
    }

    fn lower_map_contains(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let descriptor = self
            .typed
            .map_contains(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let map = descriptor.receiver().expression();
        let key = descriptor.key().expression();
        let infix = matches!(descriptor.form(), UnitMapContainsForm::Infix { .. });
        let (first, second) = if infix { (key, map) } else { (map, key) };
        let key_type = descriptor.key_type();
        let Some(first) = self.lower_map_comparison_operand(first, key, key_type, span)? else {
            return Ok(LoweredValue::Diverged);
        };
        let pending_start = self.pending_operands.len();
        self.pending_operands.push(first);
        let second_span = self
            .parsed
            .ast()
            .expressions()
            .get(second)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?
            .span();
        let Some(second) = self.lower_map_comparison_operand(second, key, key_type, second_span)?
        else {
            self.pending_operands.truncate(pending_start);
            return Ok(LoweredValue::Diverged);
        };
        let first = self.pending_operands.get(pending_start).copied();
        self.pending_operands.truncate(pending_start);
        let first = first.ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let (owner, key) = if infix {
            (second, first)
        } else {
            (first, second)
        };
        let bool_ty = self.expression_ssa_type(expression, span)?;
        let result_id = self
            .function
            .append_instruction(
                self.block,
                Operation::MapContains { owner, key },
                vec![EntityType::Value(bool_ty)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let Some(EntityId::Value(val)) = result_id.1.first().copied() else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        let result = if let UnitMapContainsForm::Infix { negated: true } = descriptor.form() {
            self.append_scalar(Operation::BooleanNot { operand: val }, bool_ty, span)?
        } else {
            LoweredValue::Value(val)
        };
        self.emit_drops(UnitDropPoint::CallReturn(id))?;
        Ok(result)
    }

    pub(super) fn lower_map_put(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let descriptor = self
            .typed
            .map_put(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver();
        if receiver.source_unit() != self.source_unit {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let Some((owner, root)) = self.lower_map_operand(receiver.expression(), span)? else {
            return Ok(LoweredValue::Diverged);
        };
        let EntityId::Value(owner) = owner else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        let pending_start = self.pending_operands.len();
        self.pending_operands.push(EntityId::Value(owner));
        let lowered_key = self.lower(descriptor.key().expression())?;
        if matches!(lowered_key, LoweredValue::Diverged) {
            self.pending_operands.truncate(pending_start);
            return Ok(LoweredValue::Diverged);
        }
        let key = require_lowered_value(lowered_key, span)?;
        let key_type = super::resolve_concrete_type(
            self.typed,
            descriptor.key_type(),
            self.substitutions,
            self.static_self,
            span,
        )?;
        let (key, _) =
            self.adapt_owned_value_to_expected(descriptor.key().expression(), key, key_type, span)?;
        if self.typed.copyability(key_type) == lang_frontend::type_checking::Copyability::MoveOnly {
            // A delivered named key is also a pending argument owner on return paths.
            self.temporaries.insert(descriptor.key(), key);
        }
        self.pending_operands.push(EntityId::Value(key));
        let lowered_val = self.lower(descriptor.value().expression())?;
        if matches!(lowered_val, LoweredValue::Diverged) {
            self.pending_operands.truncate(pending_start);
            return Ok(LoweredValue::Diverged);
        }
        let val = require_lowered_value(lowered_val, span)?;
        let (val, _) = self.adapt_owned_value_to_expected(
            descriptor.value().expression(),
            val,
            descriptor.value_type(),
            span,
        )?;
        let owner = self.pending_operands.get(pending_start).copied();
        let key = self.pending_operands.get(pending_start + 1).copied();
        self.pending_operands.truncate(pending_start);
        let (Some(EntityId::Value(owner)), Some(EntityId::Value(key))) = (owner, key) else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        let receiver_span = self
            .parsed
            .ast()
            .expressions()
            .get(descriptor.receiver().expression())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?
            .span();
        let container_type =
            self.expression_ssa_type(descriptor.receiver().expression(), receiver_span)?;
        let result_id = self
            .function
            .append_instruction(
                self.block,
                Operation::MapPut {
                    owner,
                    key,
                    value: val,
                },
                vec![EntityType::Value(container_type)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let Some(EntityId::Value(new_owner)) = result_id.1.first().copied() else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        if let Some(symbol) = root {
            self.bindings.insert(symbol, LoweredValue::Value(new_owner));
        }
        // Only MoveOnly delivery retires the caller's bindings; Copyable inputs remain usable.
        let mut delivered = Vec::new();
        for (ty, value) in [(descriptor.key_type(), key), (descriptor.value_type(), val)] {
            let ty = super::resolve_concrete_type(
                self.typed,
                ty,
                self.substitutions,
                self.static_self,
                span,
            )?;
            match self.typed.copyability(ty) {
                lang_frontend::type_checking::Copyability::MoveOnly => delivered.push(value),
                lang_frontend::type_checking::Copyability::Copyable => {}
                _ => return Err(lowering_error(LoweringErrorKind::MissingFact, span)),
            }
        }
        self.bindings.retain(|_, binding| !matches!(binding, LoweredValue::Value(value) if delivered.contains(value)));
        self.temporaries
            .retain(|_, value| !delivered.contains(value));
        self.emit_drops(UnitDropPoint::AfterExpression(descriptor.value()))?;
        self.emit_drops(UnitDropPoint::CallReturn(id))?;
        Ok(LoweredValue::Unit)
    }

    // Keep exact-type borrowed keys as their original loans. A narrower Copyable
    // key must be read and lifted into the authenticated Map key type before
    // dispatch (and before the right operand for infix membership).
    fn lower_map_comparison_operand(
        &mut self,
        expression: ExpressionId,
        key: ExpressionId,
        key_type: UnitTypeId,
        span: Span,
    ) -> Result<Option<EntityId>, LoweringError> {
        let lift = if expression == key {
            let actual = self
                .typed
                .expression_type(UnitExpressionId::new(self.source_unit, key))
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            let concrete = |ty| {
                resolve_concrete_type(self.typed, ty, self.substitutions, self.static_self, span)
            };
            let actual = concrete(actual)?;
            let expected = concrete(key_type)?;
            self.typed.copyability(expected) == Copyability::Copyable
                && matches!(self.typed.types().get(expected), Some(UnitTypeKind::Nullable(inner)) if *inner == actual)
        } else {
            false
        };
        if lift {
            let lowered = self.lower(expression)?;
            if lowered == LoweredValue::Diverged {
                return Ok(None);
            }
            let value = require_lowered_value(lowered, span)?;
            let (adapted, _) =
                self.adapt_owned_value_to_expected(expression, value, key_type, span)?;
            return Ok(Some(EntityId::Value(adapted)));
        }
        Ok(self
            .lower_map_operand(expression, span)?
            .map(|(operand, _)| operand))
    }

    fn map_owner_operand(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<(EntityId, Option<UnitSymbolId>), LoweringError> {
        self.lower_map_operand(expression, span)?
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
    }

    fn lower_map_operand(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<(EntityId, Option<UnitSymbolId>)>, LoweringError> {
        let mut node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // Locate named Borrow operands through Groups without discarding the outer
        // identity when this is a temporary requiring its own published drop fact.
        while let Expression::Group { expression } = node.payload() {
            node = self
                .parsed
                .ast()
                .expressions()
                .get(*expression)
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        }
        match node.payload() {
            Expression::Name => {
                // A real constant materialization has no local storage symbol.
                // Keep the original outer expression for its use and cleanup identity.
                if self
                    .constant_materialization_origin(
                        UnitExpressionId::new(self.source_unit, expression),
                        span,
                    )?
                    .is_none()
                {
                    let symbol = self
                        .references
                        .get(&span_key(node.span()))
                        .copied()
                        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                    if let Some(LoweredValue::Value(v)) = self.bindings.get(&symbol).copied() {
                        return Ok(Some((EntityId::Value(v), Some(symbol))));
                    }
                    if let Some(&loan) = self.borrow_bindings.get(&symbol) {
                        return Ok(Some((EntityId::Loan(loan), Some(symbol))));
                    }
                }
                let lowered = self.lower(expression)?;
                match lowered {
                    LoweredValue::Value(value) => Ok(Some((EntityId::Value(value), None))),
                    LoweredValue::Diverged => Ok(None),
                    LoweredValue::Unit => Err(lowering_error(LoweringErrorKind::MissingFact, span)),
                }
            }
            _ => {
                let lowered = self.lower(expression)?;
                match lowered {
                    LoweredValue::Value(value) => Ok(Some((EntityId::Value(value), None))),
                    LoweredValue::Diverged => Ok(None),
                    LoweredValue::Unit => Err(lowering_error(LoweringErrorKind::MissingFact, span)),
                }
            }
        }
    }

    // A whole-root replacement keeps the proof through RHS evaluation.
    // The published drop of the old owner retires it before rebinding.
    pub(super) fn can_replace_nullable_when_root(
        &self,
        expression: UnitExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(root) = self.direct_name_symbol(target, span)? else {
            return Ok(false);
        };
        let target = UnitExpressionId::new(self.source_unit, target);
        let rhs = UnitExpressionId::new(self.source_unit, value);
        Ok(self
            .nullable_proofs
            .get(&root)
            .is_some_and(|proof| proof.when_scope().is_some())
            && self.typed.assignment(expression).is_some_and(|assignment| {
                assignment.falls_through()
                    && assignment.operator() == AssignmentOperator::Assign
                    && assignment.target() == target
                    && assignment.value() == rhs
            })
            && self.owned.drops().iter().any(|fact| {
                fact.point() == UnitDropPoint::AfterExpression(rhs)
                    && fact.target() == UnitDropTarget::Named(root)
            }))
    }

    pub(super) fn lower_assignment(
        &mut self,
        expression: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        if self
            .typed
            .map_put(UnitExpressionId::new(self.source_unit, target))
            .is_some()
        {
            return self.lower_map_put(target, span);
        }
        if operator == AssignmentOperator::Assign
            && self
                .typed
                .aggregate_projection(UnitExpressionId::new(self.source_unit, target))
                .is_some()
        {
            let target_span = self
                .parsed
                .ast()
                .expressions()
                .get(target)
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?
                .span();
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                target_span,
            ));
        }
        if self.element_place_descriptor(target)?.is_some() {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let target_node = self
            .parsed
            .ast()
            .expressions()
            .get(target)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if !matches!(target_node.payload(), Expression::Name) {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                target_node.span(),
            ));
        }
        let symbol = self
            .references
            .get(&span_key(target_node.span()))
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, target_node.span()))?;
        let target_type = if operator == AssignmentOperator::Assign {
            let expression_id = UnitExpressionId::new(self.source_unit, expression);
            let descriptor = self
                .typed
                .assignment(expression_id)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            if descriptor.expression() != expression_id
                || descriptor.target() != UnitExpressionId::new(self.source_unit, target)
                || descriptor.value() != UnitExpressionId::new(self.source_unit, value)
                || descriptor.operator() != operator
                || self.typed.symbol_type(symbol) != Some(descriptor.target_type())
            {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            descriptor.target_type()
        } else {
            self.typed
                .expression_type(UnitExpressionId::new(self.source_unit, target))
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, target_node.span()))?
        };

        let (assigned, transferred) = match operator {
            AssignmentOperator::Assign => match self.lower(value)? {
                LoweredValue::Value(assigned) => {
                    let (assigned, transferred) =
                        self.adapt_owned_value_to_expected(value, assigned, target_type, span)?;
                    (LoweredValue::Value(assigned), transferred)
                }
                LoweredValue::Unit => (self.unit_binding_value(value, target_type, span)?, false),
                LoweredValue::Diverged => return Ok(LoweredValue::Diverged),
            },
            AssignmentOperator::AddAssign
            | AssignmentOperator::SubtractAssign
            | AssignmentOperator::MultiplyAssign
            | AssignmentOperator::DivideAssign
            | AssignmentOperator::RemainderAssign => {
                if !self
                    .expression_builtin_type(target, target_node.span())?
                    .is_some_and(is_integer_builtin)
                {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        target_node.span(),
                    ));
                }
                let left = match self.bindings.get(&symbol).copied() {
                    Some(LoweredValue::Value(value)) => value,
                    Some(LoweredValue::Unit | LoweredValue::Diverged) | None => {
                        return Err(lowering_error(
                            LoweringErrorKind::MissingFact,
                            target_node.span(),
                        ));
                    }
                };
                let right = match self.lower(value)? {
                    LoweredValue::Value(value) => value,
                    LoweredValue::Diverged => return Ok(LoweredValue::Diverged),
                    LoweredValue::Unit => {
                        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                    }
                };
                let target_ssa_type = self.expression_ssa_type(target, target_node.span())?;
                self.require_matching_assignment_type(value, target_ssa_type, span)?;
                let operator = assignment_operator(operator)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
                (
                    self.checked(operator, left, right, target_ssa_type, span)?,
                    false,
                )
            }
        };
        if assigned == LoweredValue::Diverged {
            return Ok(assigned);
        }
        if let LoweredValue::Value(value_id) = assigned
            && !transferred
        {
            self.transfer_owned_expression(value, value_id, span)?;
        }
        if self.typed.copyability(target_type) == Copyability::MoveOnly
            && self.bindings.contains_key(&symbol)
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        if self.nullable_proofs.contains_key(&symbol) {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if let LoweredValue::Value(value_id) = assigned {
            self.function
                .record_debug_local_update(symbol, value_id, self.block, span);
        }
        self.bindings.insert(symbol, assigned);
        Ok(LoweredValue::Unit)
    }

    fn require_matching_assignment_type(
        &self,
        value: ExpressionId,
        target_type: crate::ssa::model::SsaTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        if self.expression_ssa_type(value, span)? != target_type {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        Ok(())
    }

    pub(super) fn lower_nullable_comparison(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<LoweredValue>, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let Some(d) = self.typed.null_comparison(id) else {
            return self.lower_temporary_nullable_comparison(expression, span);
        };
        let ty = resolve_concrete_type(
            self.typed,
            d.nullable_type(),
            self.substitutions,
            self.static_self,
            span,
        )?;
        let target = self
            .type_ids
            .get(&ty)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let aggregate_presence = self.map_results.contains_key(&target);
        let (operation, reads_presence) = if let Some(&source) =
            self.borrow_bindings.get(&d.symbol())
        {
            if self.nullable_maps.contains_key(&target) {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
            // Copyable results keep the existing aggregate read. A MoveOnly result
            // reads absence through the loan without copying the wrapper.
            if aggregate_presence && self.typed.copyability(ty) == Copyability::Copyable {
                return Ok(None);
            }
            (Operation::NullableLoanIsNull { source }, false)
        } else if let Some(LoweredValue::Value(owner)) = self.bindings.get(&d.symbol()).copied() {
            if aggregate_presence {
                (
                    Operation::AggregateProject {
                        aggregate: owner,
                        field: 0,
                    },
                    true,
                )
            } else {
                (Operation::NullableIsNull { owner }, false)
            }
        } else {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        };
        let boolean = self.expression_ssa_type(expression, span)?;
        let result = self.append_scalar(operation, boolean, span)?;
        let result = if d.non_null_when_true() != reads_presence {
            let LoweredValue::Value(operand) = result else {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            };
            self.append_scalar(Operation::BooleanNot { operand }, boolean, span)?
        } else {
            result
        };
        // The descriptor bypasses operand lowering. Consume its original ASAP facts
        // only after the presence read, including the last-use nullable owner.
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let Expression::Binary { left, right, .. } = *node.payload() else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        self.emit_null_condition_drops(left)?;
        self.emit_null_condition_drops(right)?;
        self.emit_drops(UnitDropPoint::AfterBinaryOperands(id))?;
        Ok(Some(result))
    }

    pub(super) fn emit_null_condition_drops(
        &mut self,
        expression: ExpressionId,
    ) -> Result<(), LoweringError> {
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        if let Expression::Group { expression } = *node.payload() {
            self.emit_null_condition_drops(expression)?;
        }
        self.emit_drops(UnitDropPoint::AfterExpression(UnitExpressionId::new(
            self.source_unit,
            expression,
        )))
    }

    // A frontend result-cleanup fact identifies the owning temporary. Never invent
    // a drop from syntax or from a nullable type alone (borrow results share types).
    fn lower_temporary_nullable_comparison(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<LoweredValue>, LoweringError> {
        let expressions = self.parsed.ast().expressions();
        let node = expressions
            .get(expression)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = *node.payload()
        else {
            return Ok(None);
        };
        if !matches!(operator, Operator::Equal | Operator::NotEqual) {
            return Ok(None);
        }
        // A Copyable floating temporary has no cleanup fact to authorize the
        // MoveOnly path below. Its typed operands already establish the representation.
        if let Some(result) =
            self.lower_typed_nullable_equality(expression, left, operator, right, span)?
        {
            return Ok(Some(result));
        }
        let operand = if crate::ssa::lowering_support::is_null_literal(self.parsed, right) {
            left
        } else if crate::ssa::lowering_support::is_null_literal(self.parsed, left) {
            right
        } else {
            return Ok(None);
        };
        let mut leaf = operand;
        let origin = loop {
            let node = expressions
                .get(leaf)
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
            if let Expression::Group { expression } = *node.payload() {
                leaf = expression;
            } else {
                break node.span();
            }
        };
        let point =
            UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(self.source_unit, expression));
        let leaf_id = UnitExpressionId::new(self.source_unit, leaf);
        // A Copyable Char? has no temporary drop fact. Its typed result and planned
        // inline layout suffice to read the presence tag without extracting a payload.
        let copyable_char = self.typed.expression_type(leaf_id).is_some_and(|ty| {
            matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nullable(inner))
                if self.typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Char)))
                && matches!(
                    self.type_ids.get(&ty).and_then(|storage| self.ssa_types.get(storage.index())),
                    Some(SsaTypeKind::InlineNullable { inner, niche: false })
                        if self.ssa_types.get(inner.index()) == Some(&SsaTypeKind::Char)
                )
        });
        if !copyable_char {
            let target = UnitDropTarget::Temporary(leaf_id);
            let mut facts = self
                .owned
                .drops()
                .iter()
                .filter(|fact| fact.point() == point && fact.target() == target);
            let Some(fact) = facts.next() else {
                return Ok(None);
            };
            if facts.next().is_some() || fact.value_origin() != origin {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
        }
        let target = self.expression_ssa_type(leaf, origin)?;
        let aggregate_presence = self.map_results.contains_key(&target);
        if !copyable_char
            && !aggregate_presence
            && !self.nullable_maps.contains_key(&target)
            && !matches!(
                self.ssa_types.get(target.index()),
                Some(SsaTypeKind::NullableHandle { .. })
            )
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let Some(owner) = self.lower_optional_expression_value(operand)? else {
            return Ok(Some(LoweredValue::Diverged));
        };
        let operation = if aggregate_presence {
            Operation::AggregateProject {
                aggregate: owner,
                field: 0,
            }
        } else {
            Operation::NullableIsNull { owner }
        };
        let boolean = self.expression_ssa_type(expression, span)?;
        let mut result = self.append_scalar(operation, boolean, span)?;
        if (operator == Operator::NotEqual) != aggregate_presence {
            let LoweredValue::Value(operand) = result else {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            };
            result = self.append_scalar(Operation::BooleanNot { operand }, boolean, span)?;
        }
        self.emit_drops(point)?;
        Ok(Some(result))
    }

    fn lower_typed_nullable_equality(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        operator: Operator,
        right: ExpressionId,
        span: Span,
    ) -> Result<Option<LoweredValue>, LoweringError> {
        let ty = |operand| {
            self.typed
                .expression_type(UnitExpressionId::new(self.source_unit, operand))
        };
        let (Some(left_ty), Some(right_ty)) = (ty(left), ty(right)) else {
            return Ok(None);
        };
        let kind = |ty| self.typed.types().get(ty);
        let may_be_nullable = |ty| {
            matches!(
                kind(ty),
                Some(
                    UnitTypeKind::Nullable(_)
                        | UnitTypeKind::TypeParameter(_)
                        | UnitTypeKind::StaticSelf(_)
                )
            )
        };
        if kind(left_ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
            || !(may_be_nullable(left_ty) || may_be_nullable(right_ty))
        {
            return Ok(None);
        }
        let concrete =
            |ty| resolve_concrete_type(self.typed, ty, self.substitutions, self.static_self, span);
        let (left_ty, right_ty) = (concrete(left_ty)?, concrete(right_ty)?);
        if let Some(on_left) = crate::ssa::lowering_support::nullable_string_presence_on_left(
            self.typed, left_ty, right_ty,
        ) && !crate::ssa::lowering_support::is_null_literal(self.parsed, left)
            && !crate::ssa::lowering_support::is_null_literal(self.parsed, right)
        {
            return self
                .lower_nullable_text_presence(expression, left, operator, right, on_left, span)
                .map(Some);
        }
        let Some(nullable) =
            crate::ssa::lowering_support::nullable_equality_storage(self.typed, left_ty, right_ty)
        else {
            return Ok(None);
        };
        let Some(left_value) = self.lower_optional_expression_value(left)? else {
            return Ok(Some(LoweredValue::Diverged));
        };
        let (left, _) = self.adapt_owned_value_to_expected(left, left_value, nullable, span)?;
        let Some(right_value) = self.lower_optional_expression_value(right)? else {
            return Ok(Some(LoweredValue::Diverged));
        };
        let (right, _) = self.adapt_owned_value_to_expected(right, right_value, nullable, span)?;
        let operator = if operator == Operator::Equal {
            ComparisonOperator::Equal
        } else {
            ComparisonOperator::NotEqual
        };
        let ty = self.expression_ssa_type(expression, span)?;
        let result = self.append_scalar(
            Operation::Compare {
                operator,
                left,
                right,
            },
            ty,
            span,
        )?;
        self.emit_drops(UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(
            self.source_unit,
            expression,
        )))?;
        Ok(Some(result))
    }
}
