//! `borrow val q = b.xs`：只借来源字段，`b` 的兄弟字段仍可写入（Guide 10 Place 重叠）。
use super::*;
use lang_frontend::{parser::Expression, type_checking::UnitAggregateProjectionReceiver};

impl Builder<'_, '_> {
    /// 借用结果的来源 `b.xs`（`b.xs.first()`、`b.m.requireValue(k)`）：借用随结果延续，
    /// 因此同样只借该字段。返回来源借用与由外到内的全部借用。
    pub(in crate::ssa::refine::build) fn projected_result_source(
        &mut self,
        source: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        if let Some((loan, mut created)) = self.owned_field_place(source, span)? {
            created.push(loan);
            return Ok(Some((loan, created)));
        }
        let mut created = Vec::new();
        let loan = self.clone_field_loan(source, &mut created, span)?;
        Ok(loan.map(|loan| (loan, created)))
    }

    /// 初始化式是具名普通 class 局部的字段链时，从对象载荷直接借出该字段；
    /// 其余来源返回 `None`，沿用借用整个来源的路径。
    pub(super) fn owned_field_place(
        &mut self,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let mut root = self.ungrouped_expr(initializer)?;
        let owner = self
            .inputs
            .indexed_lexical_initializer_owner(self.unit(root));
        #[cfg(all(test, feature = "loan-observation-test-support"))]
        let owner = owner.or_else(|| {
            crate::ssa::refine::brx04_private::initializer(self.inputs, self.unit(root))
        });
        if let Some(owner) = owner {
            if !self.bindings.contains_key(&owner) || self.borrowed.contains_key(&owner) {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let (loan, mut created, _) = self.field_projection_loan(root, self.span(root))?;
            if created.pop() != Some(loan) || created.len() != 2 {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            return Ok(Some((loan, created)));
        }
        if self.field_projection(root).is_none() {
            return Ok(None);
        }
        while let Some(projection) = self.field_projection(root) {
            if self.inputs.lends_case_payload(root) {
                return self.projected_binding(initializer, span).map(Some);
            }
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
        self.projected_binding(initializer, span).map(Some)
    }

    /// 字段借用，以及绑定结束时须随后归还的上级借用。
    fn projected_binding(
        &mut self,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let (loan, mut created, _) = self.field_projection_loan(initializer, span)?;
        if created.pop() != Some(loan) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok((loan, created))
    }
}
