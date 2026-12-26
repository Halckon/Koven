//! `Result` 函数载荷的读取与借出（SPEC-1383）；准入规则在 subset 的同名模块。
use lang_frontend::type_checking::UnitAggregateProjectionReceiver;

use super::*;

impl Builder<'_, '_> {
    /// `Result` 载荷字段的 SSA 类型；函数载荷使用其唯一具体布局而非 callable view。
    pub(in crate::ssa::refine::build) fn payload_ssa_type(
        &self,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        match self.inputs.stored_callables.get(&payload) {
            Some(stored) => Ok(*stored),
            None => self.ssa_type(payload, span),
        }
    }

    /// 从 `Result` 取出的函数值（`?` 或已收窄的载荷字段）的布局。
    pub(super) fn stored_function_read(&self, expression: ExpressionId) -> Option<SsaTypeId> {
        let id = self.unit(expression);
        let typed = self.inputs.typed;
        let payload_field = || {
            let UnitAggregateProjectionReceiver::Expression(receiver) =
                typed.aggregate_projection(id)?.receiver()
            else {
                return None;
            };
            matches!(
                typed.types().get(typed.expression_type(receiver)?)?,
                UnitTypeKind::EnumCase { .. }
            )
            .then_some(())
        };
        if typed.result_propagation(id).is_none() {
            payload_field()?;
        }
        let payload = self.expression_type(expression).ok()?;
        self.inputs.stored_callables.get(&payload).copied()
    }

    /// 载荷字段留在原 owner 中，借成一个 callable view；返回 view、按创建顺序的借用，以及
    /// 调用后需核对析构点的接收者表达式。
    pub(super) fn lend_stored_function(
        &mut self,
        root: ExpressionId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        if self
            .inputs
            .typed
            .aggregate_projection(self.unit(root))
            .is_none()
            || self.stored_function_read(root).is_none()
        {
            return Ok(None);
        }
        let payload = self.expression_type(root)?;
        let target = *self
            .inputs
            .views
            .get(&payload)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (source, mut loans, reads) = self.field_projection_loan(root, span)?;
        let view = self.value(
            ROp::CallableViewOf { source },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        loans.push(view);
        Ok(Some((view, loans, reads)))
    }
}
