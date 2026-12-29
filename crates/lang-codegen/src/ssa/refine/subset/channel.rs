//! SPEC-0919：channel 端点类型与 channel 原语调用的 refine 准入；与 `build/channel.rs` 一一对应。
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        ElementIndexIdentity, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, IntrinsicCallable,
        IntrinsicTypeConstructor, ParameterMode, SequentialContainerKind, UnitCallReceiverOrigin,
        UnitCallTarget, UnitTypeId, UnitTypeKind, integer_literal_magnitude,
    },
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

    /// channel 原语调用的准入；其他表达式返回 `None`。具名端点（局部、绑定或捕获）或下述已认证的索引发送。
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
            && (named || self.indexed_int_sender(call, receiver).is_some())
            && arguments
                .iter()
                .all(|argument| self.expression(argument.value))
    }

    /// A local owning MutableList<Sender<Int>> can lend its checked element to
    /// the existing channel-send builder. Only the effect-free literal index
    /// and literal value slice is admitted: the channel builder materializes
    /// the value before its receiver loan, so no argument effect can precede
    /// the receiver's bounds check. Named endpoint admission is unchanged.
    fn indexed_int_sender(&mut self, call: ExpressionId, receiver: ExpressionId) -> Option<()> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let id = self.id(call);
        let operand = self.id(receiver);
        let descriptor = typed.call(id)?;
        let selected = descriptor.receiver()?;
        let int = typed.types().builtin(BuiltinType::Int)?;
        let boolean = typed.types().builtin(BuiltinType::Boolean)?;
        let [argument] = descriptor.arguments() else {
            return None;
        };
        let ast = inputs.parsed.ast().expressions();
        let Expression::Call { arguments, .. } = ast.get(call).ok()?.payload() else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        let value = self.id(actual.value);
        if descriptor.expression() != id
            || descriptor.channel_primitive() != Some(IntrinsicCallable::ChannelSend)
            || !matches!(descriptor.target(), UnitCallTarget::External(_))
            || descriptor.instance().type_arguments() != [int]
            || descriptor.return_type() != boolean
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.aborts()
            || selected.origin() != UnitCallReceiverOrigin::Expression(operand)
            || selected.mode() != ParameterMode::Borrow
            || selected.category() != ExpressionCategory::Place
            || selected.is_qualified_super()
            || !matches!(typed.types().get(selected.ty()), Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Sender, arguments
            }) if arguments.as_slice() == [int])
            || typed.copyability(selected.ty()) != Copyability::MoveOnly
            || argument.argument_index() != 0
            || argument.parameter_index() != 0
            || argument.mode() != ParameterMode::Value
            || !argument.crosses_thread()
            || argument.parameter_type() != int
            || argument.category() != ExpressionCategory::Temporary
            || actual.named_prefix.is_some()
            || actual.mode_marker.is_some()
            || !matches!(
                ast.get(actual.value).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
            || typed.expression_type(value) != Some(int)
            || typed.expression_falls_through(value) != Some(true)
            || !inputs.owned.call_site_was_entered(id)
            || inputs.owned.call_may_dispatch(id) != Some(true)
            || !inputs.owned.call_argument_completed(value)
            || inputs.function_item.is_none()
            || inputs.function_owner.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.static_self.is_some()
            || inputs.constant_owned.is_some()
        {
            return None;
        }
        let receiver_node = ast.get(receiver).ok()?;
        let Expression::Index {
            receiver: raw_container,
            index: raw_index,
        } = receiver_node.payload()
        else {
            return None;
        };
        let element = typed.element_place(operand)?;
        if element.expression() != operand
            || element.receiver() != self.id(*raw_container)
            || element.index() != self.id(*raw_index)
            || element.container() != SequentialContainerKind::MutableList
            || element.element_type() != selected.ty()
            || typed.expression_type(operand) != Some(selected.ty())
            || element.receiver().source_unit() != inputs.source_unit
            || element.index().source_unit() != inputs.source_unit
        {
            return None;
        }
        let container = element.receiver().expression();
        let index = element.index().expression();
        let container_type = typed.expression_type(element.receiver())?;
        let root = self.named_container_owner(container, container_type, false)?;
        let index_node = ast.get(index).ok()?;
        let Expression::Literal(LiteralKind::Integer(kind)) = index_node.payload() else {
            return None;
        };
        let magnitude =
            integer_literal_magnitude(inputs.sources.slice(index_node.span()).ok()?, *kind)?;
        let index_value = i128::try_from(magnitude).ok()?;
        let fact = inputs.single_receiver_facts?.receiver(inputs.owned, id)?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let (fields, indices) = place.as_terminal_element_path()?;
        if !matches!(ast.get(container).ok()?.payload(), Expression::Name)
            || self.parameter_mode(root).is_some()
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
            || !matches!(typed.types().get(container_type), Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::MutableList, arguments
            }) if arguments.as_slice() == [selected.ty()])
            || fact.call() != id
            || fact.source() != selected.origin()
            || fact.receiver_type() != selected.ty()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.begin_span() != receiver_node.span()
            || fact.end_span() != ast.get(call).ok()?.span()
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || place.root() != root
            || !fields.is_empty()
            || indices != [ElementIndexIdentity::Known(index_value)]
            || typed.expression_type(element.index()) != Some(int)
            || typed.expression_falls_through(element.index()) != Some(true)
        {
            return None;
        }
        self.expression(index).then_some(())
    }
}
