//! SPEC-0927：`Operation::Net` 的类型合同。

use super::{is_koven_int, single_value_result, value_type};
use crate::ssa::model::{
    EntityId, EntityType, Function, LoanId, LoanKind, Module, NetCall, SequentialContainerKind,
    SsaTypeId, SsaTypeKind, ValueId,
};

/// 地址字、端点字（SPEC-1033 起 `scope << 32 | family << 16 | port`）与描述符为有符号 64 位；`LocalAddr` 共享借用 `NetHandle`、
/// 独占借用 `Array<UByte>`，`Accept` 共享借用 `NetHandle`，`Close` 按值取得 `NetHandle`。NET1：
/// `PeerAddr` 同 `LocalAddr`；`Read` 独占借用数组，`Write` 共享借用数组并取 Int 偏移，
/// `ShutdownWrite` 只借 token。结果：`TcpOpen`/`TcpConnect`/`Accept`/`Read`/`Write` 为 Long，
/// `Adopt` 为 `NetHandle`，`LocalAddr`/`PeerAddr`/`Close`/`ShutdownWrite` 为 Int 状态码。NET2：
/// `UdpOpen` 同 `TcpOpen`；`SendTo` 共享借用 token 与数组并取地址标量；`ReceiveFrom` 共享借用 token、
/// 独占借用两个字节数组（互不别名由所有权 verifier 的借用冲突规则保证），三者结果均为 Long。NET3：
/// `UdpConnect` 同 `TcpOpen`；`WriteRange`/`Send` 共享借用、`ReadRange` 独占借用数组，三者取两个 Int
/// 区间端点；`SendToRange` 在 `SendTo` 的操作数上多取两个 Int 区间端点；`Resolve` 共享借用 String、
/// 独占借用字节数组；结果均为 Long。SPEC-1034：`Deadline` 取一个 Long 时长；带时限形态的 loan 与
/// 值操作数同各自的无时限形态（`ReadTimed`/`WriteTimed` 同区间形态），末尾再取一个 Long 截止时间；
/// 结果均为 Long。SPEC-1044：`SendToTimed`/`SendTimed` 同 `SendToRange`/`Send`，末尾再取 Long 截止时间。
/// SPEC-1045：`ResolveTimed` 同 `Resolve`，再取 Long 截止时间。
pub(super) fn net_call_contract(
    module: &Module,
    function: &Function,
    call: NetCall<LoanId, ValueId>,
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
        }
        | NetCall::TcpConnect {
            high,
            low,
            family_port,
        }
        | NetCall::UdpOpen {
            high,
            low,
            family_port,
        }
        | NetCall::UdpConnect {
            high,
            low,
            family_port,
        } => {
            value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::Adopt { descriptor } => {
            value(descriptor, &is_long) && result.is_some_and(is_handle)
        }
        NetCall::Close { handle } => value(handle, &is_handle) && result.is_some_and(int),
        NetCall::LocalAddr { handle, raw } | NetCall::PeerAddr { handle, raw } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, raw, LoanKind::Exclusive, &|ty| {
                    is_byte_array(module, ty)
                })
                && result.is_some_and(int)
        }
        NetCall::Accept { handle } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle) && result.is_some_and(is_long)
        }
        NetCall::Read { handle, raw } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, raw, LoanKind::Exclusive, &|ty| {
                    is_byte_array(module, ty)
                })
                && result.is_some_and(is_long)
        }
        NetCall::Write {
            handle,
            bytes,
            offset,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, bytes, LoanKind::Shared, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(offset, &int)
                && result.is_some_and(is_long)
        }
        NetCall::ShutdownWrite { handle } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle) && result.is_some_and(int)
        }
        NetCall::SendTo {
            handle,
            bytes,
            high,
            low,
            family_port,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, bytes, LoanKind::Shared, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::ReceiveFrom {
            handle,
            buffer,
            raw,
        } => {
            let bytes = |ty| is_byte_array(module, ty);
            buffer != raw
                && loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, buffer, LoanKind::Exclusive, &bytes)
                && loan_is(function, raw, LoanKind::Exclusive, &bytes)
                && result.is_some_and(is_long)
        }
        NetCall::WriteRange {
            handle,
            bytes: array,
            start,
            end,
        }
        | NetCall::Send {
            handle,
            bytes: array,
            start,
            end,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, array, LoanKind::Shared, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(start, &int)
                && value(end, &int)
                && result.is_some_and(is_long)
        }
        NetCall::ReadRange {
            handle,
            buffer,
            start,
            end,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, buffer, LoanKind::Exclusive, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(start, &int)
                && value(end, &int)
                && result.is_some_and(is_long)
        }
        NetCall::SendToRange {
            handle,
            bytes,
            start,
            end,
            high,
            low,
            family_port,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, bytes, LoanKind::Shared, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(start, &int)
                && value(end, &int)
                && value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::Resolve { host, raw } => {
            super::shared_string_loan_type(module, function, host).is_some()
                && loan_is(function, raw, LoanKind::Exclusive, &|ty| {
                    is_byte_array(module, ty)
                })
                && result.is_some_and(is_long)
        }
        NetCall::ResolveTimed {
            host,
            raw,
            deadline,
        } => {
            super::shared_string_loan_type(module, function, host).is_some()
                && loan_is(function, raw, LoanKind::Exclusive, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::Deadline { timeout } => value(timeout, &is_long) && result.is_some_and(is_long),
        NetCall::TcpConnectTimed {
            high,
            low,
            family_port,
            deadline,
        } => {
            value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &is_long)
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::AcceptTimed { handle, deadline } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::ReadTimed {
            handle,
            buffer: array,
            start,
            end,
            deadline,
        }
        | NetCall::WriteTimed {
            handle,
            bytes: array,
            start,
            end,
            deadline,
        }
        | NetCall::SendTimed {
            handle,
            bytes: array,
            start,
            end,
            deadline,
        } => {
            let kind = if matches!(call, NetCall::ReadTimed { .. }) {
                LoanKind::Exclusive
            } else {
                LoanKind::Shared
            };
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, array, kind, &|ty| is_byte_array(module, ty))
                && value(start, &int)
                && value(end, &int)
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::ReceiveFromTimed {
            handle,
            buffer,
            raw,
            deadline,
        } => {
            let bytes = |ty| is_byte_array(module, ty);
            buffer != raw
                && loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, buffer, LoanKind::Exclusive, &bytes)
                && loan_is(function, raw, LoanKind::Exclusive, &bytes)
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
        NetCall::SendToTimed {
            handle,
            bytes,
            start,
            end,
            high,
            low,
            family_port,
            deadline,
        } => {
            loan_is(function, handle, LoanKind::Shared, &is_handle)
                && loan_is(function, bytes, LoanKind::Shared, &|ty| {
                    is_byte_array(module, ty)
                })
                && value(start, &int)
                && value(end, &int)
                && value(high, &is_long)
                && value(low, &is_long)
                && value(family_port, &is_long)
                && value(deadline, &is_long)
                && result.is_some_and(is_long)
        }
    }
}

/// loan 的种类与目标类型都符合。
fn loan_is(
    function: &Function,
    loan: LoanId,
    kind: LoanKind,
    target: &dyn Fn(SsaTypeId) -> bool,
) -> bool {
    matches!(
        super::entity_type(function, EntityId::Loan(loan)),
        EntityType::Loan { target: ty, kind: actual } if actual == kind && target(ty)
    )
}

/// `Array<UByte>`：元素为无符号 8 位整数的数组。
fn is_byte_array(module: &Module, ty: SsaTypeId) -> bool {
    let Some(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element,
    }) = module.type_kind(ty)
    else {
        return false;
    };
    matches!(
        module.type_kind(*element),
        Some(SsaTypeKind::Integer {
            bits: 8,
            signed: false
        })
    )
}
