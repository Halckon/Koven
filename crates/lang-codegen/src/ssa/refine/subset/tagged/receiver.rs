//! Subset rules for class owners and member-call receivers (SPEC-0358 step 3). They mirror
//! `build/place.rs` and `build/receiver.rs`.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::DeclarationId,
    ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};

use super::super::Checker;

/// The owner a class field access or receiver goes through.
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine::subset) enum Owner {
    Expression(ExpressionId),
    This(DeclarationId),
}

impl Checker<'_, '_> {
    /// Whether the current receiver may be used in `mode`: a class through its loan (an
    /// Inout receiver also serves a read), an enum by value or shared loan.
    fn receiver_serves(&self, mode: ParameterMode) -> Option<UnitTypeId> {
        let receiver = self.inputs.receiver?;
        let serves = match mode {
            ParameterMode::Borrow => true,
            ParameterMode::Inout => receiver.mode == ParameterMode::Inout,
            ParameterMode::Value => {
                receiver.mode == ParameterMode::Value
                    || self.copyability_of(receiver.ty) == Copyability::Copyable
            }
        };
        serves.then_some(receiver.ty)
    }

    /// The class (or enum) type of `owner` when it can serve an access of `mode`: a known
    /// local (lent for the access), a Borrow/Inout parameter or the current receiver.
    pub(in crate::ssa::refine::subset) fn owner_type(
        &self,
        owner: Owner,
        mode: ParameterMode,
    ) -> Option<UnitTypeId> {
        match owner {
            Owner::This(declaration) => self
                .inputs
                .receiver
                .filter(|receiver| receiver.owner == declaration)
                .and_then(|_| self.receiver_serves(mode)),
            Owner::Expression(expression) => {
                let expression = self.ungrouped(expression);
                let node = self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .ok()?;
                match node.payload() {
                    Expression::This if self.inputs.receiver.is_some() => {
                        self.receiver_serves(mode)
                    }
                    Expression::Name | Expression::This => {
                        let symbol = self.reference(expression)?;
                        if !self.known.contains(&symbol) {
                            return None;
                        }
                        if let Some(fact) = self.inputs.typed.non_null_use(self.id(expression)) {
                            let narrowed = self.c(fact.narrowed_type());
                            let view_ok = (self.class(narrowed) || self.move_value_class(narrowed))
                                && mode == ParameterMode::Borrow
                                && self.view_symbols.contains(&symbol);
                            // 自有的可空 `var` 判空后可以独占借用：取出载荷、借用、再装回。
                            let exclusive_ok = self.class(narrowed)
                                && mode == ParameterMode::Inout
                                && self.view_symbols.contains(&symbol)
                                && matches!(
                                    self.parameter_mode(symbol),
                                    None | Some(ParameterMode::Inout)
                                );
                            let copy_ok = self.value_class(narrowed)
                                && matches!(mode, ParameterMode::Borrow | ParameterMode::Value);
                            return (fact.symbol() == symbol
                                && (view_ok || exclusive_ok || copy_ok))
                                .then_some(narrowed);
                        }
                        let ty = self.symbol_type(symbol)?;
                        let serves = match (self.parameter_mode(symbol), mode) {
                            // A local is lent for the access; a Copyable one is copied.
                            (None, ParameterMode::Borrow | ParameterMode::Inout)
                            | (Some(ParameterMode::Value), ParameterMode::Borrow) => true,
                            (
                                None
                                | Some(
                                    ParameterMode::Value
                                    | ParameterMode::Borrow
                                    | ParameterMode::Inout,
                                ),
                                ParameterMode::Value,
                            ) => self.copyability_of(ty) == Copyability::Copyable,
                            (Some(ParameterMode::Borrow), ParameterMode::Borrow) => true,
                            (
                                Some(ParameterMode::Inout),
                                ParameterMode::Borrow | ParameterMode::Inout,
                            ) => true,
                            _ => false,
                        };
                        serves.then_some(ty)
                    }
                    _ => {
                        if mode == ParameterMode::Borrow {
                            self.expression_type(expression)
                        } else {
                            None
                        }
                    }
                }
            }
        }
    }

    /// A member call whose receiver fact matches its descriptor and whose receiver is a
    /// plain class (Borrow/Inout/Value), an enum (Value/Borrow), a value class (Value/Borrow),
    /// or a stateless object (Value/Borrow).
    pub(in crate::ssa::refine::subset) fn receiver_call(&mut self, call: ExpressionId) -> bool {
        let id = self.id(call);
        let typed = self.inputs.typed;
        let Some(descriptor) = typed.call(id) else {
            return false;
        };
        let Some(receiver) = descriptor.receiver() else {
            return false;
        };
        let Ok(call_node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        if let Some(proof) = self.inputs.map_receiver_result(id, descriptor) {
            let valid = self.map_require_value_descriptor(
                proof.inner.expression(),
                proof.source,
                proof.map,
            );
            self.migrated |= valid;
            return valid;
        }
        if self.inputs.map_receiver_requires_proof(receiver.origin()) {
            return false;
        }
        let receiver_fact = self.inputs.single_receiver_facts.map_or_else(
            || self.inputs.owned.receiver_fact(id),
            |index| index.receiver(self.inputs.owned, id),
        );
        if let Some(cond) = self.inputs.single_receiver_facts.map_or_else(
            || self.inputs.owned.conditional_receiver_delivery(id),
            |index| index.conditional_delivery(self.inputs.owned, id),
        ) {
            if receiver_fact.is_some()
                || self.span_has_control_transfer(call_node.span())
                || typed.call(id).map(|d| d.target()) != Some(cond.target())
                || receiver.origin() != cond.source()
                || receiver.mode() != ParameterMode::Value
                || receiver.ty() != cond.receiver_type()
                || !self.inputs.receiver.is_some_and(|this| {
                    this.owner == cond.owner()
                        && this.mode == ParameterMode::Value
                        && this.ty == self.c(cond.receiver_type())
                })
            {
                return false;
            }
            if let UnitCallReceiverOrigin::Expression(expr) = receiver.origin()
                && (expr.source_unit() != self.inputs.source_unit
                    || !self
                        .inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(self.ungrouped(expr.expression()))
                        .is_ok_and(|node| matches!(node.payload(), Expression::This)))
            {
                return false;
            }
            self.migrated = true;
            return true;
        }
        let Some(fact) = receiver_fact else {
            return false;
        };
        if fact.source() != receiver.origin()
            || self.c(fact.receiver_type()) != self.c(receiver.ty())
            || fact.is_receiver_reservation() != (receiver.mode() == ParameterMode::Inout)
            || fact.activation_point().is_some_and(|point| point != id)
        {
            return false;
        }
        let receiver_ty = self.c(receiver.ty());
        let kind_ok = match receiver.mode() {
            ParameterMode::Borrow | ParameterMode::Value => {
                self.class(receiver_ty)
                    || self.enum_type(receiver_ty)
                    || self.box_enum_type(receiver_ty)
                    || self.value_class(receiver_ty)
                    || self.move_value_class(receiver_ty)
                    || self.object_type(receiver_ty)
                    || (receiver.mode() == ParameterMode::Borrow && self.string(receiver_ty))
            }
            ParameterMode::Inout => {
                self.class(receiver_ty)
                    || self.value_class(receiver_ty)
                    || self.move_value_class(receiver_ty)
                    || self.enum_type(receiver_ty)
                    || self.box_enum_type(receiver_ty)
            }
        };
        if !kind_ok {
            return false;
        }
        if receiver.mode() == ParameterMode::Borrow
            && let UnitCallReceiverOrigin::Expression(operand) = receiver.origin()
            && operand.source_unit() == self.inputs.source_unit
            && let Some(access) = self.inputs.box_value_access(operand.expression())
            && access.payload == receiver_ty
        {
            let ok = fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                && self.box_payload(access.box_type) == Some(access.payload)
                && self.box_owner(&access);
            self.migrated |= ok;
            return ok;
        }
        // SPEC-1574：`ps[1].rs[0].show()` 沿元素之内的路径借用内层元素。
        if receiver.mode() == ParameterMode::Borrow
            && self.copyability_of(receiver_ty) == Copyability::MoveOnly
            && let UnitCallReceiverOrigin::Expression(operand) = receiver.origin()
            && operand.source_unit() == self.inputs.source_unit
            && self.inputs.is_element_within_field(operand.expression())
        {
            return self.borrowed_container_element(call, operand.expression(), receiver_ty);
        }
        if receiver.mode() == ParameterMode::Borrow
            && self.copyability_of(receiver_ty) == Copyability::MoveOnly
            && let UnitCallReceiverOrigin::Expression(operand) = receiver.origin()
            && self
                .inputs
                .typed
                .element_place(self.id(self.ungrouped(operand.expression())))
                .is_some()
        {
            #[cfg(test)]
            crate::ssa::refine::indexed_member_trace::record(
                self.inputs,
                id,
                "indexed-member-subset-enter",
            );
            // This is a read of the actual settled subset owner set, not an
            // assertion that the later membership gate has been evaluated.
            #[cfg(test)]
            if let UnitReceiverOwnershipTarget::Place(place) = fact.target() {
                crate::ssa::refine::indexed_member_trace::record(
                    self.inputs,
                    id,
                    if self.indexed_member_list_owners.contains(&place.root()) {
                        "indexed-owner-set-observed-present"
                    } else {
                        "indexed-owner-set-observed-absent"
                    },
                );
            }
            let Some((checked, owner, _)) = typed
                .call(id)
                .and_then(|descriptor| self.inputs.indexed_member_receiver(descriptor, fact))
                .filter(|(_, owner, _)| self.indexed_member_list_owners.contains(owner))
            else {
                // SPEC-1575：其余来源与元素作共享实参相同。
                return operand.source_unit() == self.inputs.source_unit
                    && self.borrowed_container_element(call, operand.expression(), receiver_ty);
            };
            let element = typed
                .element_place(self.id(self.ungrouped(checked.expression())))
                .expect("authenticated typed element epoch");
            let index = element.index().expression();
            let ok = self.known.contains(&owner) && self.expression(index);
            #[cfg(test)]
            crate::ssa::refine::indexed_member_trace::record(
                self.inputs,
                id,
                if ok {
                    "indexed-owner-subset-passed"
                } else {
                    "indexed-owner-subset-rejected"
                },
            );
            self.migrated |= ok;
            return ok;
        }
        // SPEC-1572：`g[1].hit(3)`、`k.g[1].hit(3)` 只独占这个元素。
        if receiver.mode() == ParameterMode::Inout
            && let UnitCallReceiverOrigin::Expression(element) = receiver.origin()
            && element.source_unit() == self.inputs.source_unit
            && self.inputs.element_path(element.expression()).is_some()
        {
            let ok = self.element_argument(call, element.expression(), receiver_ty);
            self.migrated |= ok;
            return ok;
        }
        // SPEC-1575：值类型的字段作 `inout` 接收者，与 `&o.v` 作实参相同。
        if receiver.mode() == ParameterMode::Inout
            && !self.class(receiver_ty)
            && let UnitCallReceiverOrigin::Expression(field) = receiver.origin()
            && field.source_unit() == self.inputs.source_unit
            && self.inputs.is_field_projection(field.expression())
        {
            return self.inout_argument(call, field.expression(), receiver_ty);
        }
        if receiver.mode() == ParameterMode::Inout && !self.class(receiver_ty) {
            if self.span_has_control_transfer(call_node.span())
                || fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            {
                return false;
            }
            let ok = match (receiver.origin(), fact.target()) {
                (
                    UnitCallReceiverOrigin::ImplicitThis(declaration),
                    UnitReceiverOwnershipTarget::This(owner),
                ) => {
                    declaration == *owner
                        && self.inputs.receiver.is_some_and(|this| {
                            this.owner == declaration
                                && this.mode == ParameterMode::Inout
                                && this.ty == receiver_ty
                        })
                }
                (
                    UnitCallReceiverOrigin::Expression(expr),
                    UnitReceiverOwnershipTarget::This(owner),
                ) => {
                    expr.source_unit() == self.inputs.source_unit
                        && self
                            .inputs
                            .parsed
                            .ast()
                            .expressions()
                            .get(self.ungrouped(expr.expression()))
                            .is_ok_and(|node| matches!(node.payload(), Expression::This))
                        && self.inputs.receiver.is_some_and(|this| {
                            this.owner == *owner
                                && this.mode == ParameterMode::Inout
                                && this.ty == receiver_ty
                        })
                }
                (
                    UnitCallReceiverOrigin::Expression(expr),
                    UnitReceiverOwnershipTarget::Place(place),
                ) if place.is_root() => {
                    expr.source_unit() == self.inputs.source_unit && {
                        let root = self.ungrouped(expr.expression());
                        self.inputs
                            .parsed
                            .ast()
                            .expressions()
                            .get(root)
                            .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                            && self.reference(root).is_some_and(|symbol| {
                                symbol == place.root()
                                    && self.known.contains(&symbol)
                                    && self.parameter_mode(symbol).is_none()
                                    && self.symbol_type(symbol) == Some(receiver_ty)
                            })
                    }
                }
                _ => false,
            };
            self.migrated |= ok;
            return ok;
        }
        if receiver.mode() == ParameterMode::Value
            && self.copyability_of(receiver_ty) == Copyability::MoveOnly
        {
            if self.span_has_control_transfer(call_node.span()) {
                return false;
            }
            match receiver.origin() {
                UnitCallReceiverOrigin::ImplicitThis(declaration) => {
                    let ok = fact.kind() == UnitReceiverOwnershipKind::Move
                        && fact.target() == &UnitReceiverOwnershipTarget::This(declaration)
                        && self.inputs.receiver.is_some_and(|this| {
                            this.owner == declaration
                                && this.mode == ParameterMode::Value
                                && this.ty == receiver_ty
                        });
                    self.migrated |= ok;
                    return ok;
                }
                UnitCallReceiverOrigin::Expression(receiver_expr) => {
                    if receiver_expr.source_unit() != self.inputs.source_unit {
                        return false;
                    }
                    let root = self.ungrouped(receiver_expr.expression());
                    // 已判空的绑定以整体移走的方式交给 `own fun`，与移入新局部相同。
                    if fact.kind() == UnitReceiverOwnershipKind::Move
                        && let Some((symbol, _)) = crate::ssa::refine::nullable_local_take::source(
                            self.inputs,
                            receiver_expr.expression(),
                            receiver_ty,
                        )
                    {
                        let ok = matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                            if place.is_root() && place.root() == symbol)
                            && self.known.contains(&symbol)
                            && self.view_symbols.remove(&symbol);
                        self.migrated |= ok;
                        return ok;
                    }
                    let target_ok = match fact.kind() {
                        UnitReceiverOwnershipKind::Move => {
                            match fact.target() {
                                UnitReceiverOwnershipTarget::This(declaration) => {
                                    self.inputs.parsed.ast().expressions().get(root).is_ok_and(
                                        |node| matches!(node.payload(), Expression::This),
                                    ) && self.inputs.receiver.is_some_and(|this| {
                                        this.owner == *declaration
                                            && this.mode == ParameterMode::Value
                                            && this.ty == receiver_ty
                                    })
                                }
                                UnitReceiverOwnershipTarget::Place(place) if place.is_root() => {
                                    self.inputs.parsed.ast().expressions().get(root).is_ok_and(
                                        |node| matches!(node.payload(), Expression::Name),
                                    ) && self.reference(root).is_some_and(|symbol| {
                                        self.known.contains(&symbol)
                                            && matches!(
                                                self.parameter_mode(symbol),
                                                None | Some(ParameterMode::Value)
                                            )
                                            && self.symbol_type(symbol) == Some(receiver_ty)
                                            && place.root() == symbol
                                    })
                                }
                                _ => false,
                            }
                        }
                        UnitReceiverOwnershipKind::Temporary => {
                            fact.target() == &UnitReceiverOwnershipTarget::Temporary(receiver_expr)
                        }
                        _ => false,
                    };
                    let ok = target_ok && self.expression(receiver_expr.expression());
                    self.migrated |= ok;
                    return ok;
                }
            }
        }
        if let UnitReceiverOwnershipTarget::Temporary(receiver_expr) = fact.target() {
            // Ordinary exits end the singleton's pending loan. A singleton
            // has no receiver drop after that loan ends.
            let dispatch = self.inputs.owned.call_may_dispatch(id);
            let singleton = std::cell::OnceCell::new();
            let object_prefix = || {
                *singleton.get_or_init(|| {
                    receiver.mode() == ParameterMode::Borrow
                        && self.inputs.carrier_return.is_none()
                        && receiver_expr.source_unit() == self.inputs.source_unit
                        && typed.call(id).is_some_and(|call| {
                            matches!(call.target(), UnitCallTarget::Symbol(_))
                                && call.result_source() == CallableResultSource::Owned
                        })
                        && self
                            .inputs
                            .source_plan
                            .call_site(self.inputs.source_token, id)
                            .is_some_and(|site| {
                                let planned_dispatch = site.dispatch_key().is_some();
                                site.delegation().is_empty()
                                    && dispatch == Some(planned_dispatch)
                                    && (planned_dispatch
                                        || typed.expression_falls_through(id) == Some(false))
                            })
                        && self.object_name(receiver_expr.expression())
                })
            };
            let allow_return = receiver.mode() == ParameterMode::Borrow
                && self.class(receiver_ty)
                && self.inputs.borrow_return.is_none()
                && self.inputs.carrier_return.is_none()
                && typed.call(id).is_some_and(|call| {
                    matches!(
                        call.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    ) && call.result_source() == CallableResultSource::Owned
                })
                && self
                    .inputs
                    .source_plan
                    .call_site(self.inputs.source_token, id)
                    .is_some_and(|site| site.delegation().is_empty());
            let temp_ok = matches!(
                (receiver.mode(), fact.kind()),
                (ParameterMode::Borrow, UnitReceiverOwnershipKind::SharedLoan)
                    | (
                        ParameterMode::Value,
                        UnitReceiverOwnershipKind::Copy | UnitReceiverOwnershipKind::Temporary
                    )
            ) && receiver.origin()
                == UnitCallReceiverOrigin::Expression(*receiver_expr)
                && receiver_expr.source_unit() == self.inputs.source_unit
                && !self.span_has_unhandled_control_transfer(call_node.span(), None, |exit| {
                    if object_prefix() {
                        return self.inputs.parsed.ast().expressions().get(exit).is_ok_and(
                            |node| match node.payload() {
                                Expression::Return { .. }
                                | Expression::Break { .. }
                                | Expression::Continue { .. } => {
                                    self.pending_call_loans_end_on(exit)
                                }
                                // A syntactic Abort can be in an unreachable suffix or
                                // have operands that exit before it is invoked.
                                _ => {
                                    self.inputs.owned.call_may_dispatch(self.id(exit)) != Some(true)
                                }
                            },
                        );
                    }
                    allow_return && self.temporary_receiver_return(*receiver_expr, exit, call)
                })
                && self.expression(receiver_expr.expression());
            self.migrated |= temp_ok;
            return temp_ok;
        }
        let kind = match receiver.mode() {
            ParameterMode::Borrow => UnitReceiverOwnershipKind::SharedLoan,
            ParameterMode::Inout => UnitReceiverOwnershipKind::ExclusiveLoan,
            ParameterMode::Value => UnitReceiverOwnershipKind::Copy,
        };
        if fact.kind() != kind {
            return false;
        }
        let owner = match receiver.origin() {
            UnitCallReceiverOrigin::Expression(expression) => {
                if expression.source_unit() != self.inputs.source_unit {
                    return false;
                }
                Owner::Expression(expression.expression())
            }
            UnitCallReceiverOrigin::ImplicitThis(declaration) => Owner::This(declaration),
        };
        let ok = self.owner_type(owner, receiver.mode()) == Some(receiver_ty)
            // `h.p.bump()`：沿普通 class 字段链逐层独占借用。
            || matches!(owner, Owner::Expression(expression)
                if receiver.mode() == ParameterMode::Inout
                    && self.nested_field_owner(expression) == Some(receiver_ty));
        if receiver.mode() == ParameterMode::Inout
            || self.box_enum_type(receiver_ty)
            || self.move_value_class(receiver_ty)
            || self.object_type(receiver_ty)
            || self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, id)
                .is_some_and(|site| !site.delegation().is_empty())
            || (matches!(fact.target(), UnitReceiverOwnershipTarget::This(_))
                && self
                    .inputs
                    .receiver
                    .is_some_and(|this| this.mode != receiver.mode()))
        {
            self.migrated |= ok;
        }
        ok
    }

    /// The builder lends the completed receiver before arguments. Ordinary
    /// return ends those pending loans before applying the edge's drop facts.
    fn temporary_receiver_return(
        &self,
        receiver: UnitExpressionId,
        transfer: ExpressionId,
        call: ExpressionId,
    ) -> bool {
        let nodes = self.inputs.parsed.ast().expressions();
        let (Ok(exit), Ok(call_node)) = (nodes.get(transfer), nodes.get(call)) else {
            return false;
        };
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return false;
        };
        let contains_exit = |span: Span| {
            span.source_id() == exit.span().source_id()
                && span.start() <= exit.span().start()
                && exit.span().end() <= span.end()
        };
        // AST arguments are in source order, including named arguments.
        let argument = arguments.partition_point(|arg| arg.span.end() < exit.span().end());
        if !matches!(exit.payload(), Expression::Return { .. })
            || !arguments
                .get(argument)
                .is_some_and(|argument| contains_exit(argument.span))
            || self.inputs.typed.expression_falls_through(receiver) != Some(true)
        {
            return false;
        }
        let Ok(origin) = nodes.get(receiver.expression()) else {
            return false;
        };
        self.inputs.typed.expression_category(receiver) == Some(ExpressionCategory::Temporary)
            && crate::ssa::refine::RefineDropIndex::unconditional_temporary_drop(
                self.inputs.drop_index,
                self.inputs.owned.drops(),
                self.id(transfer),
                receiver,
                origin.span(),
            )
    }
}
