//! Map 下标按已确定的同步查询边界释放 receiver/key，不产生返回 loan。
use super::{DropExpressionUse, DropPlanner, OwnershipCheckingError, PlannerDropPoint, ValueState};
use crate::ast::ExpressionId;

impl DropPlanner<'_, '_> {
    pub(super) fn map_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let descriptor = self
            .checker
            .typed
            .map_put(self.checker.unit_expression(target))
            .expect("selected unit Map assignment descriptor");
        let receiver = descriptor.receiver().expression();
        if !self.expression(receiver, DropExpressionUse::Place, state)? {
            return Ok(false);
        }
        let root = self
            .checker
            .borrowed_operand_place(receiver)?
            .map(|place| place.root());
        if let Some(root) = root {
            state.pending_borrows.push((target, root));
        }
        for operand in [
            descriptor.key().expression(),
            descriptor.value().expression(),
        ] {
            if !self.expression(operand, DropExpressionUse::Consume, state)? {
                state.pending_borrows.retain(|(call, _)| *call != target);
                state
                    .pending_temporaries
                    .retain(|pending| pending.control != target);
                return Ok(false);
            }
            self.register_value_argument(target, operand, state)?;
        }
        state.pending_borrows.retain(|(call, _)| *call != target);
        self.finish_pending_temporaries(target, PlannerDropPoint::CallReturn(target), state);
        if let Some(root) = root
            && !self.liveness.expression_after[assignment.index()].contains(&root)
        {
            self.drop_named_asap(PlannerDropPoint::CallReturn(target), root, state);
        }
        Ok(true)
    }
    pub(super) fn map_subscript(
        &mut self,
        id: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let descriptor = self
            .checker
            .typed
            .map_get(self.checker.unit_expression(id))
            .expect("selected unit Map query descriptor");
        self.map_query(
            id,
            [
                descriptor.receiver().expression(),
                descriptor.key().expression(),
            ],
            state,
        )
    }

    pub(super) fn map_query(
        &mut self,
        id: ExpressionId,
        operands: [ExpressionId; 2],
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.map_query_to(id, &operands, PlannerDropPoint::CallReturn(id), id, state)
    }

    /// Map 与顺序容器的 `when` 条件只借用右侧；临时容器在判定完成点析构。
    /// 以右侧自身登记保护，主体登记在 `when` 上的保护与临时值不受影响。
    pub(super) fn when_membership_query(
        &mut self,
        control: ExpressionId,
        entry: usize,
        alternative: usize,
        receiver: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.map_query_to(
            receiver,
            &[receiver],
            PlannerDropPoint::WhenComparisonCompleted {
                control,
                entry,
                alternative,
            },
            receiver,
            state,
        )
    }

    fn map_query_to(
        &mut self,
        id: ExpressionId,
        operands: &[ExpressionId],
        completion: PlannerDropPoint,
        live_after: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let mut roots = Vec::new();
        for &operand in operands {
            if !self.expression(operand, DropExpressionUse::Place, state)? {
                state.pending_borrows.retain(|(call, _)| *call != id);
                state
                    .pending_temporaries
                    .retain(|pending| pending.control != id);
                return Ok(false);
            }
            if let Some(place) = self.checker.borrowed_operand_place(operand)? {
                if state.position(place.root()).is_some() && !roots.contains(&place.root()) {
                    roots.push(place.root());
                    state.pending_borrows.push((id, place.root()));
                }
            } else if self.checker.map_borrows_element_key(id, operand)?
                && let Some(owner) = self.checker.temporary_element_owner(operand)?
            {
                let owner = owner.expression();
                let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
                self.register_pending_temporary(id, owner, origin, false, state)?;
            } else if self.is_move_only_temporary(operand) {
                let origin = self.checker.parsed.ast().expressions().get(operand)?.span();
                self.register_pending_temporary(id, operand, origin, false, state)?;
            } else if let Some(owner) = self.temporary_field_parent(operand)? {
                // `mk().n in m`、`mk().m[k]`：父对象存活到查询读完两侧操作数。
                let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
                self.register_pending_temporary(id, owner, origin, false, state)?;
            }
        }
        state.pending_borrows.retain(|(call, _)| *call != id);
        self.finish_pending_temporaries(id, completion, state);
        for root in roots {
            if !self.liveness.expression_after[live_after.index()].contains(&root) {
                self.drop_named_asap(completion, root, state);
            }
        }
        Ok(true)
    }

    /// The typed selector does not own or create either operand. Revalidate both
    /// actual Shared bindings before using the ordinary read-only selector planner.
    pub(super) fn shared_string_map_when(
        &self,
        control: ExpressionId,
        subject: ExpressionId,
        entries: &[crate::parser::WhenEntry],
        state: &ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        use crate::{
            name_resolution::SymbolKind,
            ownership_checking::OwnershipBindingKind,
            parser::{Expression, WhenCondition},
        };
        let [first, otherwise] = entries else {
            return Ok(false);
        };
        let [
            WhenCondition::Contains {
                expression: receiver,
                negated,
                ..
            },
        ] = first.conditions.as_slice()
        else {
            return Ok(false);
        };
        let control = self.checker.unit_expression(control);
        let Some(fact) = self.checker.typed.map_when_membership(control, 0, 0) else {
            return Ok(false);
        };
        let Some((key, map)) = fact.borrowed_formals() else {
            return Ok(false);
        };
        if first.else_span.is_some()
            || otherwise.else_span.is_none()
            || !otherwise.conditions.is_empty()
            || fact.control() != control
            || fact.subject() != self.checker.unit_expression(subject)
            || fact.receiver() != self.checker.unit_expression(*receiver)
            || fact.negated() != *negated
        {
            return Ok(false);
        }
        for (id, symbol) in [(subject, key), (*receiver, map)] {
            let node = self.checker.parsed.ast().expressions().get(id)?;
            if !matches!(node.payload(), Expression::Name)
                || self.checker.reference_symbol(node.span()) != Some(symbol)
                || self.checker.symbol_kind(symbol) != Some(SymbolKind::ValueParameter)
                || !self
                    .checker
                    .bindings
                    .get(&symbol)
                    .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
                || state.position(symbol).is_some()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
