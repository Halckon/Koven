//! SPEC-0927：`Operation::Net` 的类型合同。

use super::{is_koven_int, single_value_result, value_type};
use crate::ssa::model::{EntityType, Function, Module, NetCall, SsaTypeId, SsaTypeKind, ValueId};

/// 地址字与描述符为有符号 64 位，端口编码与 part 为 Koven Int；`LocalAddr` 读取描述符
/// 副本，`Close` 按值取得 `NetHandle`。结果：`TcpOpen`/`LocalAddr`
/// 为 Long，`Adopt` 为 `NetHandle`，`Close` 为 Int。
pub(super) fn net_call_contract(
    module: &Module,
    function: &Function,
    call: NetCall<ValueId>,
    results: &[EntityType],
) -> bool {
    let is_long = |ty: SsaTypeId| {
        matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::Integer {
                bits: 64,
                signed: true
            })
        )
    };
    let is_handle = |ty: SsaTypeId| matches!(module.type_kind(ty), Some(SsaTypeKind::NetHandle));
    let value = |value: ValueId, check: &dyn Fn(SsaTypeId) -> bool| {
        value_type(function, value).is_some_and(check)
    };
    let int = |ty: SsaTypeId| is_koven_int(module, ty);
    let result = single_value_result(results);
    match call {
        NetCall::TcpOpen {
            high,
            low,
            family_port,
        } => {
            value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &int)
                && result.is_some_and(is_long)
        }
        NetCall::Adopt { descriptor } => {
            value(descriptor, &is_long) && result.is_some_and(is_handle)
        }
        NetCall::LocalAddr { descriptor, part } => {
            value(descriptor, &is_long) && value(part, &int) && result.is_some_and(is_long)
        }
        NetCall::Close { handle } => value(handle, &is_handle) && result.is_some_and(int),
    }
}
