//! SPEC-1399：Elvis 左侧的调用与下标读取。
//!
//! 左侧先于分流完整求值：实参的临时值与借用在调用返回时结束，结果是自有的可空值，因此
//! 汇合只需处理结果本身。实参与接收者能否降级由普通调用准入判断，这里不按形状列举。
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{
        CallableResultSource, ExpressionCategory, UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};

/// 必然返回、交付自有 `result` 的直接调用：普通函数、方法、泛型实例、函数值与通道的 `receive`。
pub(super) fn completed_call(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    result: UnitTypeId,
) -> bool {
    let id = UnitExpressionId::new(inputs.source_unit, source);
    inputs
        .parsed
        .ast()
        .expressions()
        .get(source)
        .is_ok_and(|node| matches!(node.payload(), Expression::Call { .. }))
        && inputs.typed.expression_category(id) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(id) == Some(true)
        && inputs.typed.call(id).is_some_and(|call| {
            !call.aborts()
                && call.result_source() == CallableResultSource::Owned
                && (call.channel_primitive().is_some()
                    || matches!(
                        call.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    ) && inputs.owned.call_may_dispatch(id) == Some(true)
                    // 函数值以自有结果返回；被调用者在分流前已借用并归还。
                    || call.target() == UnitCallTarget::FunctionValue
                        && inputs.owned.call_may_dispatch(id) != Some(false))
        })
        && inputs
            .typed
            .expression_type(id)
            .and_then(|ty| inputs.concrete(ty))
            == Some(result)
}

/// `xs[i]`：可复制的可空元素按值读出，读完即归还容器借用。临时容器与具名容器同样在
/// `copyable_elvis_join` / `returning_scalar_elvis` 的后续清理点释放。
pub(super) fn copied_element(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    result: UnitTypeId,
) -> bool {
    let id = UnitExpressionId::new(inputs.source_unit, source);
    inputs.typed.expression_falls_through(id) == Some(true)
        && inputs.typed.element_place(id).is_some_and(|place| {
            inputs.concrete(place.element_type()) == Some(result)
                && matches!(
                    inputs.typed.expression_category(place.receiver()),
                    Some(ExpressionCategory::Place | ExpressionCategory::Temporary)
                )
                && inputs.typed.expression_falls_through(place.receiver()) == Some(true)
                && inputs
                    .field_chain_temporary(place.receiver().expression())
                    .is_none()
        })
}

/// `m.remove(k)`：被移除的值由结果独占。
pub(super) fn removed_entry(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    result: UnitTypeId,
) -> bool {
    let id = UnitExpressionId::new(inputs.source_unit, source);
    inputs
        .typed
        .map_remove(id)
        .is_some_and(|removal| inputs.concrete(removal.result_type()) == Some(result))
}
