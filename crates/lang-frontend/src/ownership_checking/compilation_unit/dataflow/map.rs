//! Map 下标赋值按源码顺序求值 receiver/key/value，并取得独占变异权限。
use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State,
};
use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    ownership_checking::LoanKind,
    type_checking::{Copyability, UnitMapContainsForm, UnitMapPutDescriptor},
};

impl Checker<'_> {
    /// Guide 12：Map 只读下标借用键，不能以普通值方式移出顺序容器的 MoveOnly 元素。
    pub(super) fn map_borrows_element_key(
        &self,
        query: ExpressionId,
        operand: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self
            .typed
            .map_get(self.unit_expression(query))
            .is_some_and(|get| get.key() == self.unit_expression(operand))
            && self.element_place_descriptor(operand)?.is_some()
            && self.is_element_read(operand)?)
    }

    pub(super) fn is_infix_map_membership(&self, id: ExpressionId) -> bool {
        self.typed
            .map_contains(self.unit_expression(id))
            .is_some_and(|descriptor| {
                matches!(descriptor.form(), UnitMapContainsForm::Infix { .. })
            })
    }

    /// `map[key]` 与 `key in map` 均按源码顺序借用两侧。求值第二侧时，第一侧
    /// 的共享借用仍然生效；查询完成或提前退出后，释放本次查询的保护。
    pub(super) fn check_map_query(
        &mut self,
        id: ExpressionId,
        first: ExpressionId,
        second: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let errors = self.diagnostics.len();
        let mut flows = self.check_map_operand(first, state)?;
        let owner = ActiveLoanOwner::Call(self.unit_expression(id));
        if let Some(next) = flows.next.as_mut()
            && self.diagnostics.len() == errors
            && let Some(place) = self.loan_place(first)?
        {
            let span = self.parsed.ast().expressions().get(first)?.span();
            if self.access_place(&place, AccessKind::SharedLoan, span, None, next)? {
                next.loans.push(ActiveLoan {
                    owner,
                    target: ActiveLoanTarget::Place(self.canonical_borrow_place(&place, next)),
                    kind: LoanKind::Shared,
                    reserved: false,
                    origin: span,
                });
            }
        }
        if let Some(next) = flows.next.take() {
            let checked = if self.map_borrows_element_key(id, second)?
                && (self.place(second)?.is_some()
                    || self.temporary_element_owner(second)?.is_some())
            {
                self.check_shared_receiver_read(
                    self.unit_expression(id),
                    self.unit_expression(second),
                    next,
                )?
            } else {
                self.check_map_operand(second, next)?
            };
            flows.merge(checked);
        }
        for edge in flows.states_mut() {
            edge.loans.retain(|loan| loan.owner != owner);
        }
        Ok(flows)
    }

    /// SPEC-1523：`hs[0].m["a"]` 的操作数是具名容器元素的 MoveOnly 字段时，元素地址只求值一次，
    /// 字段就地借用到查询完成；登记后不再按 `IndexPlace` 暂缓。其余操作数照常读取。
    fn check_map_operand(
        &mut self,
        operand: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(place) = self.element_field_place(operand)?.filter(|_| {
            self.typed
                .expression_type(self.unit_expression(operand))
                .is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
        }) else {
            return self.check_expression(operand, state, ExpressionUse::Read);
        };
        let errors = self.diagnostics.len();
        let mut flows = self.check_expression(
            operand,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let span = self.parsed.ast().expressions().get(operand)?.span();
        if let Some(next) = flows.next.as_mut()
            && self.diagnostics.len() == errors
            && self.access_place(&place, AccessKind::Read, span, None, next)?
        {
            self.prove_element_field(operand)?;
        }
        Ok(flows)
    }

    pub(super) fn check_map_assignment(
        &mut self,
        put: &UnitMapPutDescriptor,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let receiver = put.receiver().expression();
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.check_expression(
            receiver,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let held = self.hold_enclosing_element(put.expression(), receiver, &mut flows)?;
        let flows = self.chain_expression(
            flows,
            put.key().expression(),
            ExpressionUse::Consume {
                parameter_span: None,
            },
        )?;
        let mut flows = self.chain_expression(
            flows,
            put.value().expression(),
            ExpressionUse::Consume {
                parameter_span: None,
            },
        )?;
        if held {
            self.end_index_receiver(put.expression(), diagnostic_count, &mut flows)?;
        }
        if self.diagnostics.len() != diagnostic_count {
            return Ok(flows);
        }
        let Some(state) = flows.next.as_mut() else {
            return Ok(flows);
        };
        let span = self
            .parsed
            .ast()
            .expressions()
            .get(put.expression().expression())?
            .span();
        if !self.is_mutable_place(receiver)? {
            self.diagnostics.push(Diagnostic::new(
                self.sources,
                Severity::Error,
                self.codes.immutable_inout,
                "map update requires a mutable receiver place",
                span,
            )?);
            return Ok(flows);
        }
        if let Some(place) = self.borrowed_operand_place(receiver)?
            && self.access_place_with_expression(
                &place,
                Some(receiver),
                AccessKind::Mutation,
                span,
                None,
                state,
            )?
        {
            self.prove_element_field(receiver)?;
        }
        if self.diagnostics.len() == diagnostic_count {
            self.reject_borrowed_closure_escape(put.value().expression(), state)?;
            if self.diagnostics.len() == diagnostic_count
                && let Some(witnesses) = state.escape_witnesses.results.get(&put.value())
                && !witnesses.is_empty()
            {
                self.reject_borrowed_closure_roots(
                    put.value().expression(),
                    state,
                    witnesses.clone(),
                )?;
            }
        }
        Ok(flows)
    }
}

impl Checker<'_> {
    /// 不提交非法 outer receiver；子树自身的 move、诊断和控制流不回滚。
    pub(super) fn check_map_consume_receiver(
        &mut self,
        receiver: crate::ast::ExpressionId,
        state: State,
    ) -> Result<(Flows, bool), OwnershipCheckingError> {
        use crate::{
            diagnostic::codes,
            ownership_checking::OwnershipBindingKind,
            parser::{Expression, VariableKind},
            type_checking::UnitAggregateProjectionKind,
        };
        let errors = self.diagnostics.len();
        let deferred = self.checker_deferred.len();
        let place = self.place(receiver)?;
        let borrowed_root = place.as_ref().is_some_and(|place| {
            place.is_root()
                && (self
                    .bindings
                    .get(&place.root())
                    .is_some_and(|binding| binding.kind() != OwnershipBindingKind::Owned)
                    || state.non_owning.contains_key(&place.root()))
        });
        let local_root = place.as_ref().is_some_and(|place| {
            place.is_root()
                && self
                    .names
                    .source_units()
                    .get(place.root().source_unit().index())
                    .is_some_and(|source| {
                        crate::ownership_checking::ownership_primitive::is_local_variable(
                            source.resolution(),
                            place.root().symbol(),
                        )
                    })
                && matches!(
                    self.variable_kinds.get(&place.root()),
                    Some(VariableKind::Val | VariableKind::Var)
                )
                && !self.bindings.contains_key(&place.root())
                && !state.non_owning.contains_key(&place.root())
        });
        let mut core = receiver;
        while let Expression::Group { expression } =
            self.parsed.ast().expressions().get(core)?.payload()
        {
            core = *expression;
        }
        // unit consume_place 在 access 校验后也拒绝裸 Field 根，不提交该根的 move。
        let rejected_projection = if let Some(place) = &place {
            (place.element().is_none()
                && (self.symbol_kind(place.root())
                    == Some(crate::name_resolution::SymbolKind::Field)
                    || (matches!(
                        self.parsed.ast().expressions().get(core)?.payload(),
                        Expression::Member { .. }
                    ) && self
                        .typed
                        .aggregate_projection(self.unit_expression(core))
                        .is_some_and(|projection| {
                            projection.kind() == UnitAggregateProjectionKind::Field
                        }))))
                || self.element_place_descriptor(core)?.is_some()
        } else {
            false
        };
        if local_root || borrowed_root || rejected_projection {
            let flows = self.check_expression(
                receiver,
                state,
                ExpressionUse::Consume {
                    parameter_span: None,
                },
            )?;
            let admitted = local_root
                && self.diagnostics.len() == errors
                && self.checker_deferred.len() == deferred
                && flows.next.is_some();
            return Ok((flows, admitted));
        }
        let mut flows = self.check_expression(
            receiver,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        if self.diagnostics.len() != errors || self.checker_deferred.len() != deferred {
            return Ok((flows, false));
        }
        let Some(next) = flows.next.as_mut() else {
            return Ok((flows, false));
        };
        let span = self.parsed.ast().expressions().get(receiver)?.span();
        if let Some(place) = &place
            && (!self.access_place(place, AccessKind::Move, span, None, next)?
                || self.diagnostics.len() != errors)
        {
            return Ok((flows, false));
        }
        self.diagnostics.push(Diagnostic::new(
            self.sources,
            Severity::Error,
            codes::catalog()?.resolve(codes::INVALID_CONTAINER_MEMBER)?,
            "MutableMap.consume requires an owned local val/var root",
            span,
        )?);
        Ok((flows, false))
    }
}
