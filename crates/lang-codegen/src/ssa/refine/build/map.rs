//! `Map<K, V>` and `MutableMap<K, V>` operations in the refined CFG: construction, `.size`,
//! `.contains(key)`, `.get(key)` / `m[key]`, `.put(key, value)` / `m[key] = value`,
//! `.remove(key)`, `.consume()`, `.withValue(key, action)`, and `$map.result` comparisons.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{BinaryOperator, Expression},
    source::Span,
    type_checking::{BuiltinType, UnitMapContainsForm, UnitTypeId, UnitTypeKind},
};

mod when;
use super::{Builder, Lowered, container::element_operand::ElementRead};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{
        ComparisonOperator, EntityType, LoanKind, MapContainerKind, ScalarConstant, SsaTypeId,
        SsaTypeKind,
    },
    refine::body::{BlockRef, ROp, RTerm, Slot},
};

mod callback_view;
mod field;
mod inout;
mod query_key;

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
        if typed.map_contains(id).is_some() || typed.map_get(id).is_some() {
            return self.map_lookup(expression, span).map(Some);
        }
        if typed.map_put(id).is_some() {
            return self.map_put(expression, span).map(Some);
        }
        if typed.map_consume(id).is_some() {
            return self.map_consume(expression, span).map(Some);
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
        let map_ty = self.c(descriptor.map_type());
        // `r.success.size`：从已收窄 case 的载荷借用 Map，不把它当作独立 owner。
        if self
            .inputs
            .has_shared_field_operand_loan(expression, receiver)
            && self.is_enum_projection(self.ungrouped_expr(receiver)?)
        {
            let (owner, created, field_receivers) = self
                .borrowed_string_field_loan(receiver, map_ty, span)?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
            let result = self.value(ROp::MapSize { owner }, EntityType::Value(result_ty), span)?;
            for loan in created.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            self.drops(UnitDropPoint::CallReturn(id))?;
            for parent in field_receivers {
                self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
            }
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
            return Ok(Lowered::Value(result));
        }
        let view = self.narrowed_view(receiver)?;
        // 字段与枚举载荷里的 Map 与顺序容器一样，只借用投影，不移出父值。
        let field = if view.is_none()
            && (self.inputs.rc_value_access(receiver).is_some()
                || self
                    .inputs
                    .has_shared_field_operand_loan(expression, receiver)
                || self.inputs.field_chain_temporary(receiver).is_some()
                || self.inputs.move_only_element(receiver).is_some())
        {
            let Some(held) = self.shared_container_receiver(expression, receiver, map_ty, span)?
            else {
                return Ok(Lowered::Diverged);
            };
            Some(held)
        } else {
            None
        };
        let (owner, drop_receiver) = if let Some((loan, ..)) = &field {
            (*loan, false)
        } else if let Some(view) = view {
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
        let (created, parents) =
            field.map_or_else(Default::default, |(_, created, parents)| (created, parents));
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        if !parents.is_empty() || self.inputs.rc_value_access(receiver).is_some() {
            for parent in parents {
                self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
            }
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        }
        Ok(Lowered::Value(result))
    }

    /// Synchronous lookups borrow projected storage until the operation has read both
    /// operands. Keep those loans pending across evaluation of the second operand.
    fn map_lookup(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let typed = self.inputs.typed;
        let (receiver, key, key_ty, form) = if let Some(get) = typed.map_get(id) {
            (get.receiver(), get.key(), get.key_type(), None)
        } else {
            let contains = typed
                .map_contains(id)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (
                contains.receiver(),
                contains.key(),
                contains.key_type(),
                Some(contains.form()),
            )
        };
        let receiver = receiver.expression();
        let key = key.expression();
        let boundary = self.pending_call_loans.len();
        let mut reads = Vec::new();
        let owner = |builder: &mut Self, reads: &mut Vec<_>| {
            if let Some((rc_root, _)) = builder.inputs.rc_value_access(receiver) {
                let (owner, created, mut rc_reads) =
                    builder.rc_payload_loan(rc_root, builder.span(receiver))?;
                for loan in created {
                    builder.pending_call_loans.push(loan);
                }
                reads.append(&mut rc_reads);
                reads.push(receiver);
                Ok(Some((owner, false)))
            } else if builder.inputs.is_field_projection(receiver) {
                let field = builder.field_projection_loan(receiver, builder.span(receiver))?;
                let loan = builder.hold_element_loan(field, reads);
                reads.push(receiver);
                Ok(Some((loan, false)))
            } else if let Some(element) = builder.inputs.move_only_element(receiver) {
                // `ms[0].contains(k)`：元素留在容器里，只借用到查询完成。
                let element = builder.element_loan(&element, builder.span(receiver))?;
                Ok(element.map(|element| (builder.hold_element_loan(element, reads), false)))
            } else {
                builder.map_contains_owner(receiver, span)
            }
        };
        // 对象字段是稳定位置，没有求值动作；先求键，键提前离开时就没有待归还的 Map 借用。
        let key_first = matches!(form, Some(UnitMapContainsForm::Infix { .. }))
            || self.inputs.stable_field_place(receiver);
        let ((owner, drop_receiver), key) = if key_first {
            let Some(key) = self.map_lookup_key(key, key_ty, &mut reads)? else {
                return Ok(Lowered::Diverged);
            };
            let Some(map) = owner(self, &mut reads)? else {
                return Ok(Lowered::Diverged);
            };
            (map, key)
        } else {
            let Some(map) = owner(self, &mut reads)? else {
                return Ok(Lowered::Diverged);
            };
            let Some(key) = self.map_lookup_key(key, key_ty, &mut reads)? else {
                return Ok(Lowered::Diverged);
            };
            (map, key)
        };
        let op = if form.is_some() {
            ROp::MapContains { owner, key }
        } else {
            ROp::MapGet { owner, key }
        };
        let mut result = self.typed_value(op, expression)?;
        self.end_query_key_loans(boundary, span)?;
        if let Some(UnitMapContainsForm::Infix { negated: true }) = form {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        if drop_receiver {
            self.drop_receiver_chain(receiver)?;
        }
        for read in reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    fn map_lookup_key(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
        reads: &mut Vec<ExpressionId>,
    ) -> Result<Option<Slot>, LoweringError> {
        let ty = self.c(key_ty);
        if self.expression_type(key)? == ty && self.move_only(ty) {
            if let Some(read) = self.element_operand_loan(key)? {
                return Ok(match read {
                    ElementRead::Loan(loan) => Some(self.hold_element_loan(loan, reads)),
                    ElementRead::Diverged => None,
                });
            }
            if self.inputs.is_field_projection(key) {
                let field = self.field_projection_loan(key, self.span(key))?;
                let loan = self.hold_element_loan(field, reads);
                reads.push(key);
                return Ok(Some(loan));
            }
        }
        self.map_query_key(key, key_ty)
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
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.expression_type(key)? != self.c(key_ty) {
            return self.lent_nullable_key(key, key_ty);
        }
        if let Some((loan, created)) = self.shared_borrowed_string_loan(key)? {
            if let Some(child) = created {
                self.pending_call_loans.push(child);
            }
            return Ok(Some(loan));
        }
        let key_ty = self.c(key_ty);
        if let Some(loan) = self.field_key_loan(key, key_ty)? {
            return Ok(Some(loan));
        }
        if matches!(
            self.inputs.typed.types().get(key_ty),
            Some(UnitTypeKind::Nominal { .. } | UnitTypeKind::Nullable(_))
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
        if let Some(owner) = self.nullable_key_binding(key, key_ty)? {
            return Ok(Some(owner));
        }
        let Some(value) = self.query_key_value(key)? else {
            return Ok(None);
        };
        self.adapt_borrowed(value, key, key_ty).map(Some)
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

    fn map_with_value(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        self.map_with_value_for_holder(expression, span, None)
    }

    pub(super) fn map_with_value_for_holder(
        &mut self,
        expression: ExpressionId,
        span: Span,
        retained: Option<super::retained_map_choice::RetainedMapAction>,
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
        let query_loans = self.pending_call_loans.len();
        let rc_loan = if let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) {
            Some(self.rc_payload_loan(rc_root, receiver_span)?)
        } else {
            None
        };
        let field = if rc_loan.is_some() {
            None
        } else if let Some(element) = self.inputs.move_only_element(receiver) {
            let Some(map) = self.element_map(&element, receiver)? else {
                return Ok(Lowered::Diverged);
            };
            Some(map)
        } else {
            self.field_map(receiver)?
        };
        let view = self.narrowed_view(receiver)?;
        let map_loan = if let Some((loan, ..)) = &rc_loan {
            *loan
        } else if let Some(field) = &field {
            field.loan
        } else if let Some(view) = view {
            view
        } else if let Some(source) = self.inout_loan(self.named_container_symbol(receiver, span)?) {
            // `withValue` is a Shared query even when its named receiver is an
            // incoming exclusive parameter. Keep that parameter intact and end
            // only this query's reborrow, after the key and callback loans.
            let map_ty = self.expression_type(receiver)?;
            let target = self.ssa_type(map_ty, receiver_span)?;
            let loan = self.value(
                ROp::SharedReborrow { source },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                receiver_span,
            )?;
            self.pending_call_loans.push(loan);
            loan
        } else if let Some(&loan) = self
            .borrowed
            .get(&self.named_container_symbol(receiver, span)?)
        {
            loan
        } else {
            let symbol = self.named_container_symbol(receiver, span)?;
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
            loan
        };
        if retained.is_some()
            && (rc_loan.is_some()
                || field.is_some()
                || view.is_some()
                || self
                    .borrowed
                    .get(&self.named_container_symbol(receiver, span)?)
                    != Some(&map_loan))
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let key_expr = descriptor.key().expression();
        let key_span = self.span(key_expr);
        let key_ssa = self.ssa_type(self.c(descriptor.key_type()), key_span)?;
        let (key_loan, key_read) =
            if let Some(loan) = self.map_query_key_loan(key_expr, descriptor.key_type())? {
                (loan, Some(key_expr))
            } else {
                let Some(owner) = self.map_query_key(key_expr, descriptor.key_type())? else {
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
                (loan, None)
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
        let (result, created_action, action_read) = if let Some(receipt) =
            self.inputs.owned.map_callback_choice(id)
        {
            if retained.is_some() {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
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
        } else if retained.is_none()
            && let Some(callback) = self.worker_callback(expression, action_expr)?
        {
            let result = self.map_callback_view(map_loan, key_loan, callback, result_ty, span)?;
            (result, Vec::new(), Some(action_expr))
        } else {
            let action = if let Some(retained) = retained {
                Some(self.retained_map_action_loan(retained, action_expr, action_span)?)
            } else {
                self.runtime_initializer_loan(action_expr, action_span)?
            };
            let Some((action_loan, created_action, action_read)) = action else {
                return Ok(Lowered::Diverged);
            };
            let result = match self.callback_view(action_expr, action_loan)? {
                Some(view) => self.map_callback_view(map_loan, key_loan, view, result_ty, span)?,
                None => self.value(
                    ROp::MapWithValue {
                        source: map_loan,
                        key: key_loan,
                        action: action_loan,
                    },
                    EntityType::Value(result_ty),
                    span,
                )?,
            };
            (result, created_action, action_read)
        };
        for loan in created_action.into_iter().rev() {
            self.pending_call_loans.retain(|&active| active != loan);
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        // 键的借用排在 Map 借用之后登记，按相反次序先归还；此前的登记仍未变动。
        self.end_query_key_loans(query_loans, span)?;
        for arg in [key_read, action_read].into_iter().flatten() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
        }
        if let Some((_, created, reads)) = rc_loan {
            for loan in created.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            for read in reads {
                self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
            }
            self.drops(UnitDropPoint::AfterExpression(self.unit(receiver)))?;
        }
        if view.is_some() {
            self.drop_receiver_chain(receiver)?;
        }
        if let Some(retained) = retained {
            self.finish_retained_map_call(retained, id, span)?;
        } else {
            self.drops(UnitDropPoint::CallReturn(id))?;
        }
        if let Some(field) = field {
            self.finish_field_map(field, receiver)?;
        }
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
            if let Some(symbol) = self.inputs.unproven_null_root(expression, operand) {
                let result =
                    self.unproven_null_comparison(expression, (symbol, operand), operator, span)?;
                return Ok(Some(result));
            }
            if let Some(lowered) =
                self.element_null_comparison(expression, operand, operator, span)?
            {
                return Ok(Some(lowered));
            }
            if let Some(lowered) =
                self.field_null_comparison(expression, operand, operator, span)?
            {
                return Ok(Some(lowered));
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
    /// `AggregateProject { field: 0 }` (for `$map.result.tX`) or `NullableIsNull` (for an owned
    /// MoveOnly inline nullable), so its drops are emitted once.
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
        let nullable = self.c(fact.nullable_type());
        let nullable_ssa = self.ssa_type(nullable, span)?;
        let (presence, true_on_present) = if self.types.map_results.contains_key(&nullable_ssa) {
            (
                ROp::AggregateProject {
                    aggregate: owner,
                    field: 0,
                },
                true,
            )
        } else if self.move_only(nullable)
            && matches!(
                self.types.ssa_types.get(nullable_ssa.index()),
                Some(crate::ssa::model::SsaTypeKind::InlineNullable { .. })
            )
        {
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
