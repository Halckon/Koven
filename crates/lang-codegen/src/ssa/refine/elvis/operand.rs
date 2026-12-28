//! SPEC-1399：Elvis 作构造实参、容器写入的值与赋值的右侧。
//!
//! 这些操作先按源码顺序求值全部操作数，之后才借用目标并写入，因此汇合时没有未决借用；已求值的
//! 临时值由外层表达式持有，两条边都不改动，构造端在汇合处逐项核对。
use super::{super::RefineInputs, position};
use lang_frontend::{
    ast::ExpressionId,
    parser::{CallArgument, Expression},
    type_checking::{ParameterMode, UnitCallReceiverOrigin, UnitExpressionId},
};

/// `call` 是构造或容器写入时，`expression` 是否位于它的某个操作数；其他调用返回 `None`。
pub(super) fn stored_operand(
    inputs: &RefineInputs<'_>,
    call: ExpressionId,
    arguments: &[CallArgument],
    expression: ExpressionId,
) -> Option<bool> {
    let typed = inputs.typed;
    let id = UnitExpressionId::new(inputs.source_unit, call);
    let receiver = typed
        .container_append(id)
        .map(|fact| fact.receiver())
        .or_else(|| typed.container_insert_at(id).map(|fact| fact.receiver()))
        .or_else(|| typed.map_put(id).map(|fact| fact.receiver()));
    let stores = match receiver {
        Some(receiver) => settled_place(inputs, receiver.expression()),
        None if typed.construction(id).is_some() || typed.container_construction(id).is_some() => {
            true
        }
        None => return None,
    };
    let falls_through = |value| {
        typed.expression_falls_through(UnitExpressionId::new(inputs.source_unit, value))
            == Some(true)
    };
    Some(
        stores
            && arguments.iter().all(|actual| actual.mode_marker.is_none())
            && arguments
                .iter()
                .position(|actual| position::argument_value(inputs, actual.value, expression))
                .is_some_and(|index| {
                    arguments[..index]
                        .iter()
                        .all(|actual| falls_through(actual.value))
                }),
    )
}

/// 赋值目标：`x`、`c.f`，以及 `m[k]`、`xs[i]`——键与下标先于右侧求值，写入时才借用容器。
pub(super) fn write_target(inputs: &RefineInputs<'_>, target: ExpressionId) -> bool {
    let nodes = inputs.parsed.ast().expressions();
    match nodes.get(target).map(|node| node.payload()) {
        Ok(Expression::Index { receiver, index }) => {
            settled_place(inputs, *receiver)
                && inputs
                    .typed
                    .expression_falls_through(UnitExpressionId::new(inputs.source_unit, *index))
                    == Some(true)
        }
        _ => settled_place(inputs, target),
    }
}

/// 没有接收者，或接收者是共享借用的具名位置：借用跨越两条边，由构造端在汇合处核对。
pub(super) fn settled_receiver(
    inputs: &RefineInputs<'_>,
    call: &lang_frontend::type_checking::UnitCallDescriptor,
) -> bool {
    call.receiver().is_none_or(|receiver| {
        receiver.mode() == ParameterMode::Borrow
            && match receiver.origin() {
                UnitCallReceiverOrigin::Expression(value) => {
                    value.source_unit() == inputs.source_unit
                        && settled_place(inputs, value.expression())
                }
                UnitCallReceiverOrigin::ImplicitThis(_) => true,
            }
    })
}

/// 求值没有副作用的位置：`this`、局部名字，或对象的字段链。
fn settled_place(inputs: &RefineInputs<'_>, target: ExpressionId) -> bool {
    let target = position::ungroup_expr(inputs, target);
    inputs
        .parsed
        .ast()
        .expressions()
        .get(target)
        .is_ok_and(|node| matches!(node.payload(), Expression::Name | Expression::This))
        || inputs.stable_field_place(target)
}
