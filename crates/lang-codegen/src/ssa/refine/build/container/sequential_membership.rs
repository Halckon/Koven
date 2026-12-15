//! SPEC-0973：顺序容器 `element in c` 复用普通调用 lowering；`!in` 对调用结果取反。
use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression},
    source::Span,
};

use super::{Builder, Lowered, ROp};
use crate::ssa::lowering_support::LoweringError;

impl Builder<'_, '_> {
    /// 前端把二元 `in`/`!in` 节点登记为可信比较函数调用时，按源码顺序 `[left, right]` 作实参降级；
    /// 其他节点返回 `None`。
    pub(super) fn sequential_membership(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let Some(arguments) = self
            .inputs
            .typed
            .call(self.unit(expression))
            .and_then(|descriptor| descriptor.source_arguments(self.inputs.parsed))
        else {
            return Ok(None);
        };
        let negated = matches!(
            self.node(expression)?.0,
            Expression::Binary {
                operator: BinaryOperator::NotIn,
                ..
            }
        );
        Ok(Some(match self.call(expression, &arguments, span)? {
            Lowered::Value(result) if negated => {
                Lowered::Value(self.typed_value(ROp::BooleanNot { operand: result }, expression)?)
            }
            lowered => lowered,
        }))
    }
}
