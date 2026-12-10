//! SPEC-0918：受信 `thread(move { ... })`、`Thread.join()` 与 `Thread<T>` 存储的 refine 准入；
//! 与 `build/thread.rs` 一一对应。
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind},
};

use super::Checker;
use lang_frontend::ownership_checking::ClosureCaptureMode;

impl Checker<'_, '_> {
    /// `Thread<T>`，`T` 为 Unit 或受支持的存储类型。
    pub(super) fn thread_type_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Thread,
                arguments,
            }) if matches!(arguments.as_slice(), [result]
                if self.unit(*result) || self.storage_type_seen(*result, active))
        )
    }

    /// 线程表面调用的准入；其他表达式返回 `None`。
    pub(super) fn thread_operation(&mut self, expression: ExpressionId) -> Option<bool> {
        let id = self.id(expression);
        if let Some(argument) = self
            .inputs
            .typed
            .call(id)
            .and_then(crate::ssa::thread_spawn::thread_spawn_argument)
        {
            let accepted = self.thread_spawn(expression, argument);
            self.migrated |= accepted;
            return Some(accepted);
        }
        let receiver = self.inputs.typed.thread_join_receiver(id)?;
        let accepted = receiver.source_unit() == self.inputs.source_unit
            && self
                .expression_type(receiver.expression())
                .is_some_and(|ty| self.storage_type(ty))
            && self.expression(receiver.expression());
        self.migrated |= accepted;
        Some(accepted)
    }

    /// 实参是只含 owned 捕获的 lambda 字面量，结果是受支持的 `Thread<T>`。
    fn thread_spawn(&mut self, call: ExpressionId, argument: usize) -> bool {
        let Ok(Expression::Call { arguments, .. }) = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(call)
            .map(|node| node.payload().clone())
        else {
            return false;
        };
        let Some(lambda) = arguments.get(argument).map(|argument| argument.value) else {
            return false;
        };
        let lambda_literal = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(lambda)
            .is_ok_and(|node| matches!(node.payload(), Expression::Lambda { .. }));
        let owned_captures = self
            .inputs
            .callables
            .get(&self.id(lambda))
            .is_some_and(|callable| {
                callable
                    .captures
                    .iter()
                    .all(|capture| capture.mode == ClosureCaptureMode::Owned)
            });
        lambda_literal
            && owned_captures
            && self.lambda_formation(lambda)
            && self
                .expression_type(call)
                .is_some_and(|ty| self.storage_type(ty))
    }
}
