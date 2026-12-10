//! SPEC-0918：受信 `thread(move { ... })` 与 `Thread.join()` 的 refine 构建（ADR-0045）。
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, parser::Expression, source::Span,
    type_checking::UnitExpressionId,
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, SsaTypeKind},
    refine::body::ROp,
};

impl Builder<'_, '_> {
    /// 受信 `thread` 调用或 `join` 调用时构建并返回结果；其他表达式返回 `None`。
    pub(super) fn thread_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        if let Some(argument) = self
            .inputs
            .typed
            .call(id)
            .and_then(crate::ssa::thread_spawn::thread_spawn_argument)
        {
            return self.thread_spawn(expression, argument, span).map(Some);
        }
        if let Some(receiver) = self.inputs.typed.thread_join_receiver(id) {
            return self.thread_join(id, receiver, span).map(Some);
        }
        Ok(None)
    }

    /// 在调用点形成具体闭包并整体移入启动包；不经过 `thread` 的函数体。
    fn thread_spawn(
        &mut self,
        call: ExpressionId,
        argument: usize,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let (Expression::Call { arguments, .. }, _) = self.node(call)? else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let lambda = arguments
            .get(argument)
            .map(|argument| argument.value)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // 只接受 lambda 字面量：函数类型值没有可单态化的具体闭包（ADR-0045 第 1 层）。
        if !matches!(self.node(lambda)?.0, Expression::Lambda { .. }) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let thread_type = self.ssa_type(self.expression_type(call)?, span)?;
        let Some(closure) = self.required(lambda)? else {
            return Ok(Lowered::Diverged);
        };
        self.deliver(lambda);
        let thread = self.value(
            ROp::ThreadSpawn { closure },
            EntityType::Value(thread_type),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(self.unit(call)))?;
        Ok(Lowered::Value(thread))
    }

    /// 按值消费句柄，等待线程结束并交付结果；Unit 结果没有 SSA 值。
    fn thread_join(
        &mut self,
        call: UnitExpressionId,
        receiver: UnitExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if receiver.source_unit() != self.inputs.source_unit {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let Some(thread) = self.required(receiver.expression())? else {
            return Ok(Lowered::Diverged);
        };
        let EntityType::Value(thread_type) = self.body.slots[thread.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let Some(SsaTypeKind::Thread { result }) =
            self.types.ssa_types.get(thread_type.index()).cloned()
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.deliver(receiver.expression());
        let lowered = if self.types.ssa_types.get(result.index()) == Some(&SsaTypeKind::Unit) {
            self.push(ROp::ThreadJoin { thread }, Vec::new(), span)?;
            Lowered::Unit
        } else {
            Lowered::Value(self.value(
                ROp::ThreadJoin { thread },
                EntityType::Value(result),
                span,
            )?)
        };
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(lowered)
    }
}
