//! `Map<K, V>` and `MutableMap<K, V>` operations in the refined CFG: construction, `.size`,
//! `.contains(key)`, `.get(key)` / `m[key]`, `.put(key, value)` / `m[key] = value`,
//! `.remove(key)`, `.consume()`, `.withValue(key, action)`, and `$map.result` comparisons.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{BinaryOperator, Expression},
    source::Span,
    type_checking::{
        BuiltinType, UnitMapContainsForm, UnitMapWhenMembershipDescriptor, UnitTypeId, UnitTypeKind,
    },
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{
        ComparisonOperator, EntityType, LoanKind, MapContainerKind, ScalarConstant, SsaTypeId,
        SsaTypeKind,
    },
    refine::body::{BlockRef, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    pub(super) fn map_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        if let Some(receiver) = self.inputs.non_completing_map_receiver(id) {
            return match self.expression(receiver)? {
                Lowered::Diverged => Ok(Some(Lowered::Diverged)),
                _ => Err(error(LoweringErrorKind::InvalidModel, span)),
            };
        }
        let typed = self.inputs.typed;
        if typed.map_construction(id).is_some() {
            return self.map_construction(expression, span).map(Some);
        }
        if typed.map_size(id).is_some() {
            return self.map_size(expression, span).map(Some);
        }
        if typed.map_contains(id).is_some() {
            return self.map_contains(expression, span).map(Some);
        }
        if typed.map_put(id).is_some() {
            return self.map_put(expression, span).map(Some);
        }
        if typed.map_consume(id).is_some() {
            return self.map_consume(expression, span).map(Some);
        }
        if typed.map_get(id).is_some() {
            return self.map_get(expression, span).map(Some);
        }
        if typed.map_remove(id).is_some() {
            return self.map_remove(expression, span).map(Some);
        }
        if typed.map_with_value(id).is_some() {
            return self.map_with_value(expression, span).map(Some);
        }
        Ok(None)
    }

    pub(super) fn is_map_put_target(&self, target: ExpressionId) -> bool {
        self.inputs.typed.map_put(self.unit(target)).is_some()
    }

    fn drop_receiver_chain(&mut self, mut receiver: ExpressionId) -> Result<(), LoweringError> {
        let mut chain = vec![receiver];
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(receiver) {
            receiver = inner;
            chain.push(receiver);
        }
        for expr in chain.into_iter().rev() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(expr)))?;
        }
        Ok(())
    }

    fn map_construction(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let map_type = self.ssa_type(self.expression_type(expression)?, span)?;
        if self
            .inputs
            .typed
            .map_construction(id)
            .is_some_and(|descriptor| descriptor.entry_type().is_some())
        {
            return self.non_empty_map_construction(expression, map_type, span);
        }
        let slot = self.value(
            ROp::MapConstruct { map_type },
            EntityType::Value(map_type),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(slot))
    }

    /// SPEC-0968：先从左到右求值全部 `Pair` 实参，再在新的 `MutableMap` 上按序拆键值并
    /// `MapPut`（重复键沿用 put 的替换语义）；`mapOf` 最后经 `MapConsume` 交付只读 Map。
    /// 实参求值中途离开时，已形成的 `Pair` 仍是待清理临时值，Map 尚未构造。
    fn non_empty_map_construction(
        &mut self,
        expression: ExpressionId,
        map_type: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let Expression::Call { arguments, .. } = self.node(expression)?.0 else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let mut entries = Vec::with_capacity(arguments.len());
        for argument in &arguments {
            let Some(slot) = self.required(argument.value)? else {
                return Ok(Lowered::Diverged);
            };
            let slot = self.snapshot_binding_if_name(argument.value, slot)?;
            entries.push((argument.value, slot));
        }
        let Some(&SsaTypeKind::MapContainer { kind, key, value }) =
            self.types.ssa_types.get(map_type.index)
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let mutable = match kind {
            MapContainerKind::MutableMap => map_type,
            MapContainerKind::Map => self
                .types
                .ssa_types
                .iter()
                .position(|candidate| {
                    *candidate
                        == SsaTypeKind::MapContainer {
                            kind: MapContainerKind::MutableMap,
                            key,
                            value,
                        }
                })
                .map(|index| SsaTypeId {
                    module: map_type.module,
                    index,
                })
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
        };
        for (argument, _) in &entries {
            self.deliver(*argument);
        }
        let owner = self.value(
            ROp::MapConstruct { map_type: mutable },
            EntityType::Value(mutable),
            span,
        )?;
        for (argument, pair) in entries {
            let key_slot = self.body.slot(EntityType::Value(key));
            let value_slot = self.body.slot(EntityType::Value(value));
            let explode = if self.move_only(self.expression_type(argument)?) {
                ROp::AggregateExplode { aggregate: pair }
            } else {
                ROp::AggregateCopyExplode { aggregate: pair }
            };
            self.push(explode, vec![key_slot, value_slot], span)?;
            self.push(
                ROp::MapPut {
                    owner,
                    key: key_slot,
                    value: value_slot,
                },
                vec![owner],
                span,
            )?;
        }
        let result = if kind == MapContainerKind::Map {
            self.value(
                ROp::MapConsume { owner, map_type },
                EntityType::Value(map_type),
                span,
            )?
        } else {
            owner
        };
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    fn map_size(&mut self, expression: ExpressionId, span: Span) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_size(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let view = self.narrowed_view(receiver)?;
        let (owner, drop_receiver) = if let Some(view) = view {
            (view, true)
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            (
                self.borrowed
                    .get(&symbol)
                    .or_else(|| self.bindings.get(&symbol))
                    .copied()
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
                false,
            )
        } else {
            let Some(slot) = self.required(receiver)? else {
                return Ok(Lowered::Diverged);
            };
            (slot, true)
        };
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.value(ROp::MapSize { owner }, EntityType::Value(result_ty), span)?;
        if drop_receiver {
            self.drop_receiver_chain(receiver)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    fn map_contains(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_contains(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let key = descriptor.key().expression();
        let (map_operand, key_operand) = match descriptor.form() {
            UnitMapContainsForm::Method => {
                let Some(map_operand) = self.map_contains_owner(receiver, span)? else {
                    return Ok(Lowered::Diverged);
                };
                (map_operand, self.map_query_key(key, descriptor.key_type())?)
            }
            UnitMapContainsForm::Infix { .. } => {
                let Some(key_operand) = self.map_query_key(key, descriptor.key_type())? else {
                    return Ok(Lowered::Diverged);
                };
                let Some(map_operand) = self.map_contains_owner(receiver, span)? else {
                    return Ok(Lowered::Diverged);
                };
                (map_operand, Some(key_operand))
            }
        };
        let Some(key) = key_operand else {
            return Ok(Lowered::Diverged);
        };
        let (owner, drop_receiver) = map_operand;
        let mut result = self.typed_value(ROp::MapContains { owner, key }, expression)?;
        if let UnitMapContainsForm::Infix { negated: true } = descriptor.form() {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        if drop_receiver {
            self.drop_receiver_chain(receiver)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    pub(super) fn map_when_contains(
        &mut self,
        fact: UnitMapWhenMembershipDescriptor,
        key: Slot,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let receiver = fact.receiver().expression();
        let key_ty = self.ssa_type(self.c(fact.key_type()), span)?;
        let map_ty = self.ssa_type(self.c(fact.map_type()), span)?;
        if self.body.slots.get(key.0) != Some(&EntityType::Value(key_ty))
            || !matches!(self.types.ssa_types.get(map_ty.index()),
                Some(SsaTypeKind::MapContainer { key: actual, .. }) if *actual == key_ty)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.reject_early_map_selector_drops(receiver, span)?;
        let Some((owner, temporary)) = self.map_contains_owner(receiver, span)? else {
            return Ok(());
        };
        let point = UnitDropPoint::WhenComparisonCompleted {
            control: fact.control(),
            entry: fact.entry(),
            alternative: fact.alternative(),
        };
        let owner_type = self.body.slots.get(owner.0);
        if temporary {
            let expected_target = UnitDropTarget::Temporary(fact.receiver());
            let expected_span = self.span(receiver);
            let drops = self.collect_drops(point);
            let mut receiver_rows = drops.iter().filter(|(_, target, _)| {
                *target == expected_target
                    || matches!(target, UnitDropTarget::Temporary(id) if self.temporaries.get(id) == Some(&owner))
            });
            if owner_type != Some(&EntityType::Value(map_ty))
                || self.temporaries.get(&fact.receiver()) != Some(&owner)
                || !receiver_rows.next().is_some_and(|(_, target, origin)| {
                    *target == expected_target && *origin == expected_span
                })
                || receiver_rows.next().is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        } else if owner_type != Some(&EntityType::Value(map_ty))
            && owner_type
                != Some(&EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: map_ty,
                })
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let boolean = self.boolean_type(span)?;
        let condition = self.value(
            ROp::MapContains { owner, key },
            EntityType::Value(boolean),
            span,
        )?;
        self.drops(point)?;
        let (when_true, when_false) = if fact.negated() {
            (next, matched)
        } else {
            (matched, next)
        };
        self.terminate(
            RTerm::Branch {
                condition,
                when_true,
                when_false,
            },
            span,
        )
    }

    fn map_contains_owner(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, bool)>, LoweringError> {
        if let Some(view) = self.narrowed_view(receiver)? {
            return Ok(Some((view, true)));
        }
        if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return Ok(Some((owner, false)));
        }
        Ok(self.required(receiver)?.map(|slot| (slot, true)))
    }

    fn map_query_key_loan(
        &self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if let Some(loan) = self.borrowed_string_loan(key)? {
            return Ok(Some(loan));
        }
        let key_ty = self.c(key_ty);
        if matches!(
            self.inputs.typed.types().get(key_ty),
            Some(UnitTypeKind::Nominal { .. })
        ) {
            return self.borrowed_move_only_loan(key, key_ty);
        }
        Ok(None)
    }

    fn map_query_key(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if let Some(loan) = self.map_query_key_loan(key, key_ty)? {
            return Ok(Some(loan));
        }
        self.required(key)
    }

    pub(super) fn map_put(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_put(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let key_expr = descriptor.key().expression();
        let Some(key) = self.required(key_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let key = self.snapshot_binding_if_name(key_expr, key)?;
        let value_expr = descriptor.value().expression();
        let Some(val) = self.required(value_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let value_ty = self.c(descriptor.value_type());
        let val = self.adapt(val, value_expr, value_ty)?;
        if self.move_only(self.c(descriptor.key_type())) {
            self.deliver(key_expr);
        }
        if self.move_only(value_ty) {
            self.deliver(value_expr);
        }
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.push(
            ROp::MapPut {
                owner: binding,
                key,
                value: val,
            },
            vec![binding],
            span,
        )?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.value()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    fn map_consume(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_consume(id)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let symbol = self.named_container_symbol(receiver, span)?;
        if let Some(view) = self.narrowed_view(receiver)? {
            self.active_views.retain(|v| v.slot != view);
            for frame in &mut self.loops {
                frame.views = frame.views.min(self.active_views.len());
            }
            let wrapper = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let inner_ssa = self.ssa_type(self.c(descriptor.receiver_type()), span)?;
            let owner = self.value(
                ROp::NullableTake {
                    owner: wrapper,
                    proof: view,
                },
                EntityType::Value(inner_ssa),
                self.span(receiver),
            )?;
            self.sync_dead();
            self.dead.insert(symbol);
            self.drop_receiver_chain(receiver)?;
            let map_type = self.ssa_type(self.expression_type(expression)?, span)?;
            let result = self.value(
                ROp::MapConsume { owner, map_type },
                EntityType::Value(map_type),
                span,
            )?;
            self.drops(UnitDropPoint::CallReturn(id))?;
            return Ok(Lowered::Value(result));
        }
        let Some(owner) = self.required(receiver)? else {
            return Ok(Lowered::Diverged);
        };
        self.deliver(receiver);
        self.sync_dead();
        self.dead.insert(symbol);
        let map_type = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.value(
            ROp::MapConsume { owner, map_type },
            EntityType::Value(map_type),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    fn map_get(&mut self, expression: ExpressionId, span: Span) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_get(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let view = self.narrowed_view(receiver)?;
        let (owner, drop_receiver) = if let Some(view) = view {
            (view, true)
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            (
                self.borrowed
                    .get(&symbol)
                    .or_else(|| self.bindings.get(&symbol))
                    .copied()
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
                false,
            )
        } else {
            let Some(slot) = self.required(receiver)? else {
                return Ok(Lowered::Diverged);
            };
            (slot, true)
        };
        let key_expr = descriptor.key().expression();
        let Some(key) = self.map_query_key(key_expr, descriptor.key_type())? else {
            return Ok(Lowered::Diverged);
        };
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.value(
            ROp::MapGet { owner, key },
            EntityType::Value(result_ty),
            span,
        )?;
        if drop_receiver {
            self.drop_receiver_chain(receiver)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    fn map_remove(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_remove(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let key_expr = descriptor.key().expression();
        let Some(key) = self.map_query_key(key_expr, descriptor.key_type())? else {
            return Ok(Lowered::Diverged);
        };
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let removed = self.body.slot(EntityType::Value(result_ty));
        self.push(
            ROp::MapRemove {
                owner: binding,
                key,
            },
            vec![binding, removed],
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    fn map_with_value(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_with_value(id)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let receiver_span = self.span(receiver);
        let symbol = self.named_container_symbol(receiver, span)?;
        let view = self.narrowed_view(receiver)?;
        let (map_loan, created_map) = if let Some(view) = view {
            (view, None)
        } else if let Some(&loan) = self.borrowed.get(&symbol) {
            (loan, None)
        } else {
            let map_ty = self.expression_type(receiver)?;
            let map_ssa = self.ssa_type(map_ty, receiver_span)?;
            let owner = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, receiver_span))?;
            let place = self.value(
                ROp::RootPlace { owner },
                EntityType::Place(map_ssa),
                receiver_span,
            )?;
            let loan = self.value(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: map_ssa,
                },
                receiver_span,
            )?;
            self.pending_call_loans.push(loan);
            (loan, Some(loan))
        };
        let key_expr = descriptor.key().expression();
        let key_span = self.span(key_expr);
        let key_ssa = self.ssa_type(self.c(descriptor.key_type()), key_span)?;
        let (key_loan, created_key, key_read) =
            if let Some(loan) = self.map_query_key_loan(key_expr, descriptor.key_type())? {
                (loan, None, Some(key_expr))
            } else {
                let Some(owner) = self.required(key_expr)? else {
                    return Ok(Lowered::Diverged);
                };
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(key_ssa),
                    key_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: key_ssa,
                    },
                    key_span,
                )?;
                self.pending_call_loans.push(loan);
                (loan, Some(loan), None)
            };
        let action_expr = descriptor.action().expression();
        let action_span = self.span(action_expr);
        if self
            .inputs
            .typed
            .expression_falls_through(descriptor.action())
            == Some(false)
        {
            return match self.expression(action_expr)? {
                Lowered::Diverged => Ok(Lowered::Diverged),
                _ => Err(error(LoweringErrorKind::InvalidModel, action_span)),
            };
        }
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let (result, created_action, action_read) =
            if let Some(receipt) = self.inputs.owned.map_callback_choice(id) {
                (
                    self.selected_map_callback(
                        &descriptor,
                        receipt,
                        map_loan,
                        key_loan,
                        result_ty,
                        span,
                    )?,
                    Vec::new(),
                    None,
                )
            } else {
                let Some((action_loan, created_action, action_read)) =
                    self.runtime_initializer_loan(action_expr, action_span)?
                else {
                    return Ok(Lowered::Diverged);
                };
                let result = self.value(
                    ROp::MapWithValue {
                        source: map_loan,
                        key: key_loan,
                        action: action_loan,
                    },
                    EntityType::Value(result_ty),
                    span,
                )?;
                (result, created_action, action_read)
            };
        for loan in created_action
            .into_iter()
            .rev()
            .chain(created_key)
            .chain(created_map)
        {
            self.pending_call_loans.retain(|&active| active != loan);
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for arg in [key_read, action_read].into_iter().flatten() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
        }
        if view.is_some() {
            self.drop_receiver_chain(receiver)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    pub(super) fn wrap_map_result(
        &mut self,
        payload: Slot,
        result_ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let boolean = self.ssa_type(boolean, span)?;
        let present = self.value(
            ROp::Constant(ScalarConstant::Boolean(true)),
            EntityType::Value(boolean),
            span,
        )?;
        self.value(
            ROp::AggregateConstruct {
                aggregate: result_ty,
                fields: vec![present, payload],
            },
            EntityType::Value(result_ty),
            span,
        )
    }

    /// Lowers temporary null comparisons (`m.get(k) == null`, `m.remove(k) != null`) and
    /// scalar `$map.result.tX` equality (`m[k] == value`, `removed == hit`).
    pub(super) fn nullable_equality_binary(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        if !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
            return Ok(None);
        }
        let null_operand =
            if crate::ssa::lowering_support::is_null_literal(self.inputs.parsed, right) {
                Some(left)
            } else if crate::ssa::lowering_support::is_null_literal(self.inputs.parsed, left) {
                Some(right)
            } else {
                None
            };
        if let Some(operand) = null_operand {
            let operand_ty = self.expression_type(operand)?;
            if !matches!(
                self.inputs.typed.types().get(operand_ty),
                Some(UnitTypeKind::Nullable(_))
            ) {
                return Ok(None);
            }
            let field = self.ungrouped_expr(operand)?;
            if self.inputs.is_nullable_string(operand_ty)
                && self
                    .inputs
                    .typed
                    .aggregate_projection(self.unit(field))
                    .is_some_and(|projection| {
                        projection.kind()
                            == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
                            && self.c(projection.ty()) == operand_ty
                    })
            {
                let (source, loans, receivers) = self.field_projection_loan(field, span)?;
                let bool_ty = self.ssa_type(self.expression_type(expression)?, span)?;
                let mut result = self.value(
                    ROp::NullableLoanIsNull { source },
                    EntityType::Value(bool_ty),
                    span,
                )?;
                for loan in loans.into_iter().rev() {
                    self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                }
                let mut reads = vec![operand];
                let mut grouped = operand;
                while let (Expression::Group { expression: inner }, _) = self.node(grouped)? {
                    grouped = inner;
                    reads.push(grouped);
                }
                for read in receivers.into_iter().chain(reads.into_iter().rev()) {
                    self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
                }
                self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
                if operator == BinaryOperator::NotEqual {
                    result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
                }
                return Ok(Some(Lowered::Value(result)));
            }
            let Some(owner) = self.required(operand)? else {
                return Ok(Some(Lowered::Diverged));
            };
            let nullable_ssa = self.ssa_type(operand_ty, span)?;
            let bool_ty = self.ssa_type(self.expression_type(expression)?, span)?;
            let aggregate_presence = self.types.map_results.contains_key(&nullable_ssa);
            let mut result = if aggregate_presence {
                self.value(
                    ROp::AggregateProject {
                        aggregate: owner,
                        field: 0,
                    },
                    EntityType::Value(bool_ty),
                    span,
                )?
            } else {
                self.value(
                    ROp::NullableIsNull { owner },
                    EntityType::Value(bool_ty),
                    span,
                )?
            };
            if (operator == BinaryOperator::NotEqual) != aggregate_presence {
                result = self.value(
                    ROp::BooleanNot { operand: result },
                    EntityType::Value(bool_ty),
                    span,
                )?;
            }
            self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
            return Ok(Some(Lowered::Value(result)));
        }
        let left_ty = self.expression_type(left)?;
        let right_ty = self.expression_type(right)?;
        if self.inputs.is_nullable_string_equality(left_ty, right_ty) {
            return Ok(None);
        }
        if let Some(nullable) = crate::ssa::lowering_support::nullable_equality_storage(
            self.inputs.typed,
            left_ty,
            right_ty,
        ) {
            // Each operand is evaluated in its own storage before conversion for this comparison.
            let outer_nullable = self.expected_nullable.take();
            let result = (|| {
                let Some(left_slot) = self.required(left)? else {
                    return Ok(Some(Lowered::Diverged));
                };
                let left_slot = self.snapshot_binding_if_name(left, left_slot)?;
                let left = self.adapt(left_slot, left, nullable)?;
                let Some(right_slot) = self.required(right)? else {
                    return Ok(Some(Lowered::Diverged));
                };
                let right = self.adapt(right_slot, right, nullable)?;
                self.finish_nullable_equality(expression, operator, left, right)
            })();
            self.expected_nullable = outer_nullable;
            return result;
        }
        let left_map_res = self.map_result_ssa(left_ty)?;
        let right_map_res = self.map_result_ssa(right_ty)?;
        if left_map_res.is_none() && right_map_res.is_none() {
            return Ok(None);
        }
        let Some(mut left_slot) = self.required(left)? else {
            return Ok(Some(Lowered::Diverged));
        };
        let Some(mut right_slot) = self.required(right)? else {
            return Ok(Some(Lowered::Diverged));
        };
        if let Some(res_ty) = left_map_res
            && right_map_res.is_none()
        {
            right_slot = self.wrap_map_result(right_slot, res_ty, span)?;
        }
        if let Some(res_ty) = right_map_res
            && left_map_res.is_none()
        {
            left_slot = self.wrap_map_result(left_slot, res_ty, span)?;
        }
        self.finish_nullable_equality(expression, operator, left_slot, right_slot)
    }

    fn finish_nullable_equality(
        &mut self,
        expression: ExpressionId,
        operator: BinaryOperator,
        left: Slot,
        right: Slot,
    ) -> Result<Option<Lowered>, LoweringError> {
        let operator = if operator == BinaryOperator::Equal {
            ComparisonOperator::Equal
        } else {
            ComparisonOperator::NotEqual
        };
        let result = self.typed_value(
            ROp::Compare {
                operator,
                left,
                right,
            },
            expression,
        )?;
        self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
        Ok(Some(Lowered::Value(result)))
    }

    fn map_result_ssa(&self, ty: UnitTypeId) -> Result<Option<SsaTypeId>, LoweringError> {
        if !matches!(
            self.inputs.typed.types().get(ty),
            Some(UnitTypeKind::Nullable(_))
        ) {
            return Ok(None);
        }
        let ssa = self.ssa_type(ty, self.inputs.span)?;
        Ok(self.types.map_results.contains_key(&ssa).then_some(ssa))
    }

    /// Evaluates a value-form named `null_comparison` on a local binding using
    /// `AggregateProject { field: 0 }` (for `$map.result.tX`) or `NullableIsNull`.
    pub(super) fn named_null_comparison_value(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        let Some(fact) = self.inputs.typed.null_comparison(id) else {
            return Ok(None);
        };
        let Some(&owner) = self.bindings.get(&fact.symbol()) else {
            return Ok(None);
        };
        let nullable_ssa = self.ssa_type(self.c(fact.nullable_type()), span)?;
        let (presence, true_on_present) = if self.types.map_results.contains_key(&nullable_ssa) {
            (
                ROp::AggregateProject {
                    aggregate: owner,
                    field: 0,
                },
                true,
            )
        } else if matches!(
            self.types.ssa_types.get(nullable_ssa.index()),
            Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner, niche: true })
                if matches!(self.types.ssa_types.get(inner.index()), Some(crate::ssa::model::SsaTypeKind::StringOwner))
        ) {
            (ROp::NullableIsNull { owner }, false)
        } else {
            return Ok(None);
        };
        let bool_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let mut result = self.value(presence, EntityType::Value(bool_ty), span)?;
        if fact.non_null_when_true() != true_on_present {
            result = self.value(
                ROp::BooleanNot { operand: result },
                EntityType::Value(bool_ty),
                span,
            )?;
        }
        let (Expression::Binary { left, right, .. }, _) = self.node(expression)? else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let mut operand_drops = Vec::new();
        for mut operand in [left, right] {
            loop {
                if let Ok((Expression::Group { expression: inner }, _)) = self.node(operand) {
                    operand_drops.extend(
                        self.collect_drops(UnitDropPoint::AfterExpression(self.unit(operand))),
                    );
                    operand = inner;
                } else {
                    operand_drops.extend(
                        self.collect_drops(UnitDropPoint::AfterExpression(self.unit(operand))),
                    );
                    break;
                }
            }
        }
        operand_drops.extend(self.collect_drops(UnitDropPoint::AfterBinaryOperands(id)));
        self.emit_drops(&operand_drops)?;
        self.finish_drops(&operand_drops);
        Ok(Some(Lowered::Value(result)))
    }
}
