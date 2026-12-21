// 仅在隔离副本内追加到 refine/elvis.rs。这里继续使用常规调用降低及其所有权校验。
fn e02_lookup(
    inputs: &RefineInputs<'_>,
    source: UnitExpressionId,
    payload: UnitTypeId,
    wrapper: UnitTypeId,
) -> bool {
    let Some(call) = inputs.typed.call(source) else {
        return false;
    };
    inputs
        .typed
        .signatures()
        .e02_private_read(inputs.names.names(), call.target())
        .is_some()
        && matches!(call.arguments(), [index] if index.mode() == ParameterMode::Value
            && inputs.typed.types().builtin(BuiltinType::Int) == Some(index.parameter_type()))
        && call
            .receiver()
            .is_some_and(|receiver| receiver.mode() == ParameterMode::Borrow)
        && call.instance().type_arguments() == [payload]
        && inputs.typed.copyability(payload) == Copyability::Copyable
        && !matches!(
            inputs.typed.types().get(payload),
            Some(UnitTypeKind::Nullable(_))
        )
        && call.result_source() == CallableResultSource::Owned
        && call.return_type() == wrapper
        && inputs.owned.call_may_dispatch(source) == Some(true)
}
