//! SPEC-1333：只读运算借用的元素要求容器存活到整个运算完成，提前退出时由既有挂起清理释放。
use super::*;

impl DropPlanner<'_, '_> {
    /// 求值元素地址，返回运算完成后才可析构的容器。
    pub(super) fn element_read_operand(
        &mut self,
        operand: ExpressionId,
        state: &mut ValueState,
    ) -> Result<(bool, Option<StringOperandDrop>), OwnershipCheckingError> {
        if !self.expression(operand, DropExpressionUse::Place, state)? {
            return Ok((false, None));
        }
        if let Some(place) = self.checker.element_read_place(operand)? {
            let root = place.root();
            return Ok((
                true,
                state
                    .position(root)
                    .is_some()
                    .then_some(StringOperandDrop::Named(root)),
            ));
        }
        let Some(owner) = self.checker.element_read_temporary(operand)? else {
            return Ok((true, None));
        };
        let owner = owner.expression();
        let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
        Ok((true, Some(StringOperandDrop::Temporary(owner, origin))))
    }

    /// 普通插值操作数按值读取；元素借用则持续到整个字符串完成；具名容器记入 `roots`，由字符串完成点统一析构。
    pub(super) fn interpolated_operand(
        &mut self,
        string: ExpressionId,
        operand: ExpressionId,
        roots: &mut Vec<crate::name_resolution::UnitSymbolId>,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let (continues, held) = if self.checker.borrow_read_fact(operand)?.is_some() {
            self.result_read_operand(operand, state)?
        } else if self.checker.is_element_read(operand)? {
            self.element_read_operand(operand, state)?
        } else {
            return self.expression(operand, DropExpressionUse::Read, state);
        };
        match held {
            Some(StringOperandDrop::Named(root)) if continues => {
                state.pending_borrows.push((string, root));
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
            Some(StringOperandDrop::Temporary(owner, origin)) if continues => {
                self.register_pending_temporary(string, owner, origin, false, state)?;
            }
            _ => {}
        }
        Ok(continues)
    }

    /// 字符串已完成：先放开借用保护，再按最后使用析构具名容器。
    pub(super) fn finish_interpolated_elements(
        &mut self,
        string: ExpressionId,
        roots: Vec<crate::name_resolution::UnitSymbolId>,
        state: &mut ValueState,
    ) {
        state
            .pending_borrows
            .retain(|(control, _)| *control != string);
        for root in roots.into_iter().rev() {
            if !self.liveness.expression_after[string.index()].contains(&root) {
                self.drop_named_asap(PlannerDropPoint::AfterExpression(string), root, state);
            }
        }
    }

    /// 求值借用结果操作数，返回运算完成后才可析构的具名来源。
    pub(super) fn result_read_operand(
        &mut self,
        operand: ExpressionId,
        state: &mut ValueState,
    ) -> Result<(bool, Option<StringOperandDrop>), OwnershipCheckingError> {
        // `Place` 使成员链不在自己的读取点清理来源。
        if !self.expression(operand, DropExpressionUse::Place, state)? {
            return Ok((false, None));
        }
        let source = self.result_read_source(operand, state)?;
        Ok((true, source.map(StringOperandDrop::Named)))
    }

    /// 借用结果的具名来源；仍由本作用域持有时才需要在使用处之后析构。
    fn result_read_source(
        &self,
        operand: ExpressionId,
        state: &ValueState,
    ) -> Result<Option<crate::name_resolution::UnitSymbolId>, OwnershipCheckingError> {
        let root = match self
            .checker
            .borrow_read_fact(operand)?
            .map(|fact| fact.origin())
        {
            Some(crate::ownership_checking::UnitLoanTarget::Place(place)) => Some(place.root()),
            _ => None,
        };
        Ok(root.filter(|&root| state.position(root).is_some()))
    }

    /// 成员表达式自己就是借用结果的使用处（`xs.first().age`）。
    pub(super) fn reads_result_alone(
        &self,
        member: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self
            .checker
            .borrow_read_fact(member)?
            .is_some_and(|fact| fact.consumer() == self.checker.unit_expression(member)))
    }

    /// 字段复制后立即归还来源，并按最后使用析构具名来源。
    pub(super) fn copied_result_member(
        &mut self,
        member: ExpressionId,
        receiver: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let continues = self.expression(receiver, DropExpressionUse::Place, state)?;
        let source = if continues {
            self.result_read_source(member, state)?
        } else {
            None
        };
        self.finish_interpolated_elements(member, Vec::from_iter(source), state);
        Ok(continues)
    }
}
