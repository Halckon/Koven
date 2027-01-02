//! 文件、目录、进程与时间调用的操作数和结果类型。
use super::{integer, is_koven_int, shared_string_loan_type, single_value_result, value_type};
use crate::ssa::model::{
    EntityId, EntityType, FileCall, Function, LoanId, LoanKind, Module, SsaTypeId, SsaTypeKind,
    ValueId,
};

/// SPEC-0926：路径为 shared String loan、写入字节为 shared `Array<UByte>` loan；
/// 句柄为有符号 64 位、上限与索引为 Koven Int；结果按形态为 UByte、Long 句柄或 Int。
pub(super) fn file_call_contract(
    module: &Module,
    function: &Function,
    call: FileCall<LoanId, ValueId>,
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
    let value_is = |value: ValueId, long: bool| {
        value_type(function, value).is_some_and(|ty| {
            if long {
                is_long(ty)
            } else {
                is_koven_int(module, ty)
            }
        })
    };
    let is_file_handle =
        |ty: SsaTypeId| matches!(module.type_kind(ty), Some(SsaTypeKind::FileHandle));
    let shared_handle = |loan: LoanId| {
        matches!(
            super::entity_type(function, EntityId::Loan(loan)),
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } if is_file_handle(target)
        )
    };
    let operands = match call {
        FileCall::Load { limit, .. }
        | FileCall::ReadLine { limit }
        | FileCall::DirectoryLoad { limit, .. } => value_is(limit, false),
        FileCall::ProcessExit { status } => value_is(status, false),
        FileCall::TimeMonotonicNanos { unused } | FileCall::TimeWallNanos { unused } => {
            value_is(unused, false)
        }
        FileCall::TimeSleepNanos { nanos } => value_is(nanos, true),
        FileCall::LoadedSize { handle } | FileCall::Release { handle } => value_is(handle, true),
        FileCall::LoadedByte { handle, index } => value_is(handle, true) && value_is(index, false),
        FileCall::Write { bytes, .. } => integer::shared_byte_array(module, function, bytes),
        FileCall::WriteAt { offset, bytes, .. } => {
            value_is(offset, true) && integer::shared_byte_array(module, function, bytes)
        }
        FileCall::Sync { .. } | FileCall::DirectorySync { .. } => true,
        // SPEC-1593：append 为 Koven Int，描述符为 Long；凭据只能是 `FileHandle`（不接受 `NetHandle`）。
        FileCall::SinkOpen { append, .. } => value_is(append, false),
        FileCall::Adopt { descriptor } => value_is(descriptor, true),
        FileCall::SinkWrite { handle, bytes } => {
            shared_handle(handle) && integer::shared_byte_array(module, function, bytes)
        }
        FileCall::Close { handle } => value_type(function, handle).is_some_and(is_file_handle),
        // SPEC-1594：上限与流编号为 Koven Int；读流只借用 `FileHandle`。
        FileCall::SourceOpen { .. }
        | FileCall::ReadLink { .. }
        | FileCall::EnvironmentRead { .. } => true,
        FileCall::SourceRead { handle, limit } => shared_handle(handle) && value_is(limit, false),
        FileCall::SourceReadAt {
            handle,
            offset,
            limit,
        } => shared_handle(handle) && value_is(offset, true) && value_is(limit, false),
        FileCall::SinkSync { handle } => shared_handle(handle),
        FileCall::StdinReadBytes { limit } => value_is(limit, false),
        FileCall::StreamInfo { stream }
        | FileCall::StreamIsTerminal { stream }
        | FileCall::StreamTerminalSize { stream }
        | FileCall::StreamRawEnter { stream }
        | FileCall::StreamRawRestore { stream, .. }
        | FileCall::StreamWaitReadable { stream } => value_is(stream, false),
        // SPEC-1595：follow／all 为 Koven Int；元数据只借用 `FileHandle`。
        FileCall::Metadata { follow, .. } => value_is(follow, false),
        FileCall::DirectoryCreate { all, .. } => value_is(all, false),
        FileCall::Remove { .. } | FileCall::Create { .. } => true,
        FileCall::Rename { to, replace, .. } => {
            shared_string_loan_type(module, function, to).is_some() && value_is(replace, false)
        }
        FileCall::CreateSymbolicLink { link_path, .. } => {
            shared_string_loan_type(module, function, link_path).is_some()
        }
        FileCall::HandleMetadata { handle } => shared_handle(handle),
        // SPEC-1600：占位实参为 Koven Int。
        FileCall::InvocationName { unused } | FileCall::CurrentDirectory { unused } => {
            value_is(unused, false)
        }
        // SYS-PROC：argc 为 Koven Int，packed 为 shared `Array<UByte>` loan。
        FileCall::ProcessStatus { argc, packed } => {
            value_is(argc, false) && integer::shared_byte_array(module, function, packed)
        }
        FileCall::ProcessOutput {
            argc,
            packed,
            limit,
        } => {
            value_is(argc, false)
                && value_is(limit, false)
                && integer::shared_byte_array(module, function, packed)
        }
        FileCall::ProcessStatusWith { packed } => {
            integer::shared_byte_array(module, function, packed)
        }
        FileCall::ProcessOutputWith { packed, limit } => {
            value_is(limit, false) && integer::shared_byte_array(module, function, packed)
        }
        // STD-MAP：只读 FileMapping 原语。
        FileCall::MappingOpen { .. } => true,
        FileCall::MappingSize { slot } | FileCall::MappingClose { slot } => value_is(slot, true),
        FileCall::MappingReadSlice {
            slot,
            offset,
            count,
        } => value_is(slot, true) && value_is(offset, true) && value_is(count, false),
    };
    let path = call
        .path()
        .is_none_or(|path| shared_string_loan_type(module, function, path).is_some());
    let result = single_value_result(results).is_some_and(|ty| {
        if call.returns_file_handle() {
            is_file_handle(ty)
        } else if call.returns_byte() {
            matches!(
                module.type_kind(ty),
                Some(SsaTypeKind::Integer {
                    bits: 8,
                    signed: false
                })
            )
        } else if call.returns_handle() {
            is_long(ty)
        } else {
            is_koven_int(module, ty)
        }
    });
    operands && path && result
}
