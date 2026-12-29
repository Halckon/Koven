//! `borrow val q = b.xs`：只借来源字段，`b` 的兄弟字段仍可写入（Guide 10 Place 重叠）。
use super::*;
use lang_frontend::{parser::Expression, type_checking::UnitAggregateProjectionReceiver};

impl Builder<'_, '_> {
    /// 初始化式是具名普通 class 局部的字段链时，从对象载荷直接借出该字段；
    /// 其余来源返回 `None`，沿用借用整个来源的路径。
    pub(super) fn owned_field_place(
        &mut self,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let mut root = self.ungrouped_expr(initializer)?;
        if self.field_projection(root).is_none() {
            return Ok(None);
        }
        while let Some(projection) = self.field_projection(root) {
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return Ok(None);
            };
            root = self.ungrouped_expr(receiver.expression())?;
            if self.narrowed_view(root)?.is_some() {
                return Ok(None);
            }
        }
        let (payload, name) = self.node(root)?;
        let owned = matches!(payload, Expression::Name)
            && self.is_class(self.expression_type(root)?)
            && self.reference(name).is_ok_and(|symbol| {
                self.bindings.contains_key(&symbol) && !self.borrowed.contains_key(&symbol)
            });
        if !owned {
            return Ok(None);
        }
        let (loan, mut created, _) = self.field_projection_loan(initializer, span)?;
        if created.pop() != Some(loan) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(Some((loan, created)))
    }
}
