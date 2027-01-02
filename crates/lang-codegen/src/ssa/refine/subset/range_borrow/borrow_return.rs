//! Subset rules for `borrow T from <param|this>` return bodies, receiver/parameter
//! borrow-return calls, and borrowed return places.

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{BorrowSourceLoan, UnitLoanTarget},
    parser::Expression,
    type_checking::{
        BorrowReturnOrigin, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
    },
};

use super::super::Checker;

impl Checker<'_, '_> {
    pub(super) fn result_place(&self, initializer: ExpressionId) -> bool {
        self.projected_place(initializer, false)
    }

    /// `borrow val` 的来源：`inout` 接收者的字段从独占借用再借出，接收者的其他字段仍可写入。
    pub(super) fn binding_place(&self, initializer: ExpressionId) -> bool {
        self.projected_place(initializer, true) || self.case_payload_place(initializer)
    }

    /// 已判型枚举的载荷，或载荷对象里的字段：`borrow val q = scan.success`、`e.item.name`。
    fn case_payload_place(&self, initializer: ExpressionId) -> bool {
        let mut place = self.ungrouped(initializer);
        loop {
            let Some(field) = self.inputs.typed.aggregate_projection(self.id(place)) else {
                return false;
            };
            if !self.storage_type(self.c(field.ty())) || !self.unspecialized(place) {
                return false;
            }
            if self.inputs.lends_case_payload(place) {
                return true;
            }
            match field.receiver() {
                UnitAggregateProjectionReceiver::Expression(owner)
                    if owner.source_unit() == self.inputs.source_unit
                        && self
                            .expression_type(owner.expression())
                            .is_some_and(|ty| self.class(ty) || self.move_value_class(ty)) =>
                {
                    place = self.ungrouped(owner.expression());
                }
                _ => return false,
            }
        }
    }

    /// `borrow var` 的来源：lowering 会从独占 receiver 再借出共享根，所以 mutating receiver 的字段也可用。
    pub(in crate::ssa::refine::subset) fn cursor_place(&self, source: ExpressionId) -> bool {
        self.projected_place(source, true)
    }

    fn projected_place(&self, initializer: ExpressionId, exclusive_receiver: bool) -> bool {
        let root = self.ungrouped(initializer);
        let id = self.id(root);
        let Some(ty) = self.expression_type(root) else {
            return false;
        };
        if !self.storage_type(ty) {
            return false;
        }
        if let Some(projection) = self.inputs.typed.aggregate_projection(id) {
            if projection.kind() != UnitAggregateProjectionKind::Field
                || self.c(projection.ty()) != ty
                || !self.unspecialized(root)
            {
                return false;
            }
            if self.inputs.borrowed_case_field(id).is_some()
                || self.borrowed_enum_payload(projection) == Some(true)
            {
                return true;
            }
            let (owner_ty, receiver_ok) = match projection.receiver() {
                UnitAggregateProjectionReceiver::Expression(receiver) => {
                    if receiver.source_unit() != self.inputs.source_unit {
                        return false;
                    }
                    let Some(owner_ty) = self.expression_type(receiver.expression()) else {
                        return false;
                    };
                    let source = receiver.expression();
                    (owner_ty, self.projected_place(source, exclusive_receiver))
                }
                UnitAggregateProjectionReceiver::This(_) => {
                    let Some(receiver) = self.inputs.receiver else {
                        return false;
                    };
                    (
                        receiver.ty,
                        (receiver.mode == ParameterMode::Borrow
                            || exclusive_receiver && receiver.mode == ParameterMode::Inout)
                            && self.storage_type(receiver.ty),
                    )
                }
            };
            let has_field = self.class_field(owner_ty, projection.field())
                || ((self.value_class(owner_ty) || self.move_value_class(owner_ty))
                    && self.value_signature(owner_ty).is_some_and(|(nominal, _)| {
                        nominal
                            .fields()
                            .iter()
                            .any(|candidate| candidate.symbol() == projection.field())
                    }));
            return has_field && receiver_ok;
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        match node.payload() {
            Expression::Index { .. } if exclusive_receiver => {
                let owner = self.inputs.indexed_lexical_index_owner(id);
                #[cfg(all(test, feature = "loan-observation-test-support"))]
                let owner = owner
                    .or_else(|| crate::ssa::refine::brx04_private::index_owner(self.inputs, id));
                owner.is_some_and(|owner| self.known.contains(&owner))
            }
            Expression::Name => self
                .reference(root)
                .is_some_and(|symbol| self.known.contains(&symbol)),
            Expression::This => {
                self.reference(root)
                    .is_some_and(|symbol| self.known.contains(&symbol))
                    || (self.reference(root).is_none()
                        && self.inputs.receiver.is_some_and(|receiver| {
                            receiver.mode == ParameterMode::Borrow
                                || exclusive_receiver && receiver.mode == ParameterMode::Inout
                        }))
            }
            _ => false,
        }
    }

    pub(in crate::ssa::refine::subset) fn result_call(
        &mut self,
        expression: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
    ) -> bool {
        self.result_call_with_sources(expression, source, &[])
    }

    pub(in crate::ssa::refine::subset) fn result_call_with_sources(
        &mut self,
        expression: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
        nested: &[BorrowSourceLoan<UnitExpressionId>],
    ) -> bool {
        let actual = self.ungrouped(expression);
        let id = self.id(actual);
        if source.call() != id {
            return false;
        }
        if self.inputs.typed.map_require_value(id).is_some() {
            return self.map_require_value(actual, source);
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(actual) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let Some(descriptor) = self.inputs.typed.call(id).cloned() else {
            return false;
        };
        let Some(contract) = descriptor.borrow_return() else {
            return false;
        };
        if descriptor
            .arguments()
            .iter()
            .any(|m| m.mode() == ParameterMode::Inout)
        {
            let accepted = self
                .inputs
                .exact_non_source_inout_borrow_call(id)
                .is_some_and(|proof| proof.source_loan == source);
            #[cfg(test)]
            super::super::super::route_gate_trace::x03_stage(
                self.inputs.span,
                Some(node.span()),
                "exact-caller-proof",
                accepted,
            );
            if !accepted {
                return false;
            }
        }
        if !matches!(
            descriptor.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) || !self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, id)
            .is_some_and(|site| self.inputs.function_ids.contains_key(site.key()))
        {
            return false;
        }
        match contract.origin() {
            BorrowReturnOrigin::Parameter(index) => {
                if descriptor.receiver().is_some() {
                    return false;
                }
                let Some(selected) = descriptor
                    .arguments()
                    .iter()
                    .find(|m| m.parameter_index() == index)
                    .and_then(|m| arguments.get(m.argument_index()))
                else {
                    return false;
                };
                if self.id(selected.value) != source.argument() {
                    return false;
                }
            }
            BorrowReturnOrigin::Receiver => {
                let Some(receiver) = descriptor.receiver() else {
                    return false;
                };
                if receiver.mode() != ParameterMode::Borrow {
                    return false;
                }
                match receiver.origin() {
                    UnitCallReceiverOrigin::Expression(recv) => {
                        if recv != source.argument()
                            || recv.source_unit() != self.inputs.source_unit
                        {
                            return false;
                        }
                        let recv_ty = self.c(receiver.ty());
                        let recv_expr = recv.expression();
                        if !(self.borrowed_move_only_name(recv_expr, recv_ty)
                            || self.short_range_argument(recv_expr, recv_ty)
                            || self.result_place(recv_expr)
                            || self.inputs.is_field_projection(recv_expr)
                                && self.binding_place(recv_expr)
                            || self.expression(recv_expr))
                        {
                            return false;
                        }
                    }
                    UnitCallReceiverOrigin::ImplicitThis(owner) => {
                        if source.argument() != id
                            || !self.inputs.receiver.is_some_and(|outer| {
                                outer.owner == owner && outer.mode == ParameterMode::Borrow
                            })
                        {
                            return false;
                        }
                    }
                }
            }
        }
        let values: Vec<_> = arguments.iter().map(|a| a.value).collect();
        #[cfg(test)]
        let point = node.span();
        let accepted = self.arguments_with_nested_range(actual, &values, None, nested);
        #[cfg(test)]
        super::super::super::route_gate_trace::x03_stage(
            self.inputs.span,
            Some(point),
            "borrow-result-arguments",
            accepted,
        );
        accepted
    }

    pub(in crate::ssa::refine::subset) fn borrow_return_body(
        &mut self,
        control_expr: ExpressionId,
        value_expr: ExpressionId,
    ) -> bool {
        if self.inputs.borrow_return.is_none() {
            return false;
        }
        let actual = self.ungrouped(value_expr);
        let id = self.id(actual);
        if self.inputs.abandoned_borrow_result_call(id) {
            return self.expression(value_expr);
        }
        if let Some(prepared) = self.inputs.exact_indexed_borrow_producer(id) {
            let (address, _, _) = prepared.ordered_projection();
            let ok = self.expression(address.index().expression());
            self.migrated |= ok;
            return ok;
        }
        let return_id = self.id(control_expr);
        let value_id = self.id(value_expr);
        let Some(fact) = self.inputs.borrow_return_origin(return_id, value_id) else {
            return false;
        };
        match fact.origin() {
            UnitLoanTarget::Place(place) if place.element().is_none() => {}
            UnitLoanTarget::This(_)
                if self
                    .inputs
                    .receiver
                    .is_some_and(|receiver| receiver.mode == ParameterMode::Borrow) => {}
            _ => return false,
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(actual) else {
            return false;
        };
        let ok = match node.payload() {
            Expression::Name | Expression::This | Expression::Member { .. } => {
                self.result_place(actual)
            }
            Expression::Call { .. } => self
                .inputs
                .forwarded_source(id)
                .copied()
                .is_some_and(|source| self.result_call(actual, source)),
            Expression::Index { .. } => {
                let element = self
                    .inputs
                    .typed
                    .element_place(id)
                    .map(|d| (d.receiver(), d.index()))
                    .or_else(|| {
                        self.inputs
                            .typed
                            .range_element_place(id)
                            .map(|d| (d.receiver(), d.index()))
                    });
                element.is_some_and(|(receiver, index)| {
                    receiver.source_unit() == self.inputs.source_unit
                        && index.source_unit() == self.inputs.source_unit
                        && self
                            .reference(receiver.expression())
                            .is_some_and(|symbol| self.known.contains(&symbol))
                        && self.expression(index.expression())
                })
            }
            _ => false,
        };
        self.migrated |= ok;
        ok
    }
}
