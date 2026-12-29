//! Null literal has no evaluation effects; only the completed owning operand needs cleanup.
use super::*;
use crate::parser::LiteralKind;

impl DropPlanner<'_, '_> {
    pub(super) fn drop_nullable_comparison_temporary(
        &mut self,
        binary: ExpressionId,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
    ) -> Result<(), OwnershipCheckingError> {
        if !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
            return Ok(());
        }
        let left = self.null_comparison_leaf(left)?;
        let right = self.null_comparison_leaf(right)?;
        let expressions = self.checker.parsed.ast().expressions();
        let operand = if matches!(
            expressions.get(right)?.payload(),
            Expression::Literal(LiteralKind::Null)
        ) {
            left
        } else if matches!(
            expressions.get(left)?.payload(),
            Expression::Literal(LiteralKind::Null)
        ) {
            right
        } else {
            return Ok(());
        };
        // Contextual typing can make null itself a MoveOnly nullable temporary.
        if matches!(
            expressions.get(operand)?.payload(),
            Expression::Literal(LiteralKind::Null)
        ) {
            return Ok(());
        }
        let typed = self.checker.typed;
        let Some(ty) = typed
            .expression_type(self.checker.unit_expression(operand))
            .filter(|ty| matches!(typed.types().get(*ty), Some(UnitTypeKind::Nullable(_))))
        else {
            return Ok(());
        };
        let mut owner = operand;
        // Copyable 字段读出后即清理父对象；其余字段只被借用，父对象保留到比较完成（SPEC-1393）。
        if typed.copyability(ty) != Copyability::Copyable
            && let Some(parent) = self.checker.temporary_field_owner(operand)?
        {
            owner = self.null_comparison_leaf(parent.expression())?;
        }
        if !self.is_move_only_temporary(owner) {
            return Ok(());
        }
        let node = expressions.get(owner)?;
        self.push_fact(PlannerDropFact::new(
            PlannerDropPoint::AfterBinaryOperands(binary),
            PlannerDropTarget::Temporary(owner),
            node.span(),
        ));
        Ok(())
    }

    /// `is` 的操作数与 `when` 的主体。`mk().e` 只被读取标记，读完即清理临时父对象
    /// （SPEC-1393）；Copyable 字段在读取处已经清理。
    pub(super) fn tested_operand(
        &mut self,
        operand: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        if !self.expression(operand, DropExpressionUse::Read, state)? {
            return Ok(false);
        }
        if !self.is_move_only_temporary(operand)
            && let Some(owner) = self.interpolated_temporary(operand)?
        {
            let span = self.checker.parsed.ast().expressions().get(owner)?.span();
            self.push_fact(PlannerDropFact::new(
                PlannerDropPoint::AfterExpression(operand),
                PlannerDropTarget::Temporary(owner),
                span,
            ));
        }
        Ok(true)
    }

    fn null_comparison_leaf(
        &self,
        mut expression: ExpressionId,
    ) -> Result<ExpressionId, OwnershipCheckingError> {
        while let Expression::Group { expression: inner } = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(expression)?
            .payload()
        {
            expression = *inner;
        }
        Ok(expression)
    }
}
