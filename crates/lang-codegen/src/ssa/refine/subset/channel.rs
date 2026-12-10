//! SPEC-0919：channel 端点类型与 channel 原语调用的 refine 准入；与 `build/channel.rs` 一一对应。
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{IntrinsicCallable, IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind},
};

use super::Checker;

impl Checker<'_, '_> {
    /// `Sender<T>`/`Receiver<T>`，`T` 为受支持的存储类型。
    pub(super) fn channel_endpoint_type_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Sender | IntrinsicTypeConstructor::Receiver,
                arguments,
            }) if matches!(arguments.as_slice(), [element]
                if self.storage_type_seen(*element, active))
        )
    }

    /// `Sender<T>`/`Receiver<T>`（元素须为受支持的存储类型）。
    pub(super) fn channel_endpoint(&self, ty: UnitTypeId) -> bool {
        self.channel_endpoint_type_seen(ty, &mut BTreeSet::new())
    }

    /// channel 原语调用的准入；其他表达式返回 `None`。接收者须为具名端点（局部、绑定或捕获）。
    pub(super) fn channel_operation(&mut self, expression: ExpressionId) -> Option<bool> {
        let id = self.id(expression);
        let primitive = self.inputs.typed.call(id)?.channel_primitive()?;
        let result_admitted = self
            .expression_type(expression)
            .is_some_and(|ty| self.storage_type(ty));
        let accepted = result_admitted
            && (primitive == IntrinsicCallable::ChannelOpen || self.channel_member(expression));
        self.migrated |= accepted;
        Some(accepted)
    }

    fn channel_member(&mut self, call: ExpressionId) -> bool {
        let expressions = self.inputs.parsed.ast().expressions();
        let Ok(Expression::Call {
            callee, arguments, ..
        }) = expressions.get(call).map(|node| node.payload().clone())
        else {
            return false;
        };
        let Ok(Expression::Member { receiver, safe, .. }) =
            expressions.get(callee).map(|node| node.payload().clone())
        else {
            return false;
        };
        let named = expressions
            .get(self.ungrouped(receiver))
            .is_ok_and(|node| matches!(node.payload(), Expression::Name));
        !safe
            && named
            && arguments
                .iter()
                .all(|argument| self.expression(argument.value))
    }
}
