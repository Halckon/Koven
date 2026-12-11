//! SPEC-0918：`ThreadSpawn` 与 `ThreadJoin` 的类型合同（ADR-0045 第 2 层）。

use super::value_type;
use crate::ssa::model::{
    CallableSignature, ClosureCaptureMode, EntityType, Function, Module, SsaTypeId, SsaTypeKind,
    ValueId,
};

/// 闭包实参是无参、会正常返回的函数指针或只含 owned 捕获的具体闭包；结果是返回类型对应的
/// `Thread`。共享捕获借用的是调用方栈帧，不能跨线程逃逸。
pub(super) fn thread_spawn_contract(
    module: &Module,
    function: &Function,
    closure: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(closure_type) = value_type(function, closure) else {
        return false;
    };
    let signature = match module.type_kind(closure_type) {
        Some(SsaTypeKind::FunctionPointer { signature }) => signature,
        Some(SsaTypeKind::ConcreteClosure {
            signature,
            captures,
            ..
        }) if captures
            .iter()
            .all(|capture| capture.mode == ClosureCaptureMode::Owned) =>
        {
            signature
        }
        _ => return false,
    };
    let [EntityType::Value(thread)] = results else {
        return false;
    };
    let Some(SsaTypeKind::Thread { result }) = module.type_kind(*thread) else {
        return false;
    };
    signature.parameters.is_empty()
        && !signature.never_returns
        && returns_match(module, signature, *result)
}

/// 按值消费 `Thread`，结果为 Unit 时不产生 SSA 结果，否则交付结果类型的值。
pub(super) fn thread_join_contract(
    module: &Module,
    function: &Function,
    thread: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(SsaTypeKind::Thread { result }) =
        value_type(function, thread).and_then(|ty| module.type_kind(ty))
    else {
        return false;
    };
    if module.type_kind(*result) == Some(&SsaTypeKind::Unit) {
        results.is_empty()
    } else {
        results == [EntityType::Value(*result)]
    }
}

/// Unit 结果对应无返回值的 thunk，其余结果与 thunk 的唯一返回值一致。
fn returns_match(module: &Module, signature: &CallableSignature, result: SsaTypeId) -> bool {
    match signature.returns.as_slice() {
        [] => module.type_kind(result) == Some(&SsaTypeKind::Unit),
        [returned] => *returned == result,
        _ => false,
    }
}
