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
        let element = self.checker.element_read_source(operand)?;
        if let Some(place) = self.checker.element_read_place(element)? {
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
        if !self.checker.is_element_read(operand)? {
            return self.expression(operand, DropExpressionUse::Read, state);
        }
        let (continues, held) = self.element_read_operand(operand, state)?;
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
}
