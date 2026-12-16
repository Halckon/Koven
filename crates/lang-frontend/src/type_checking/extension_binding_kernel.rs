//! F6 Slice 54 共享纯内核：`type_checking/range_extension` 与 `text_extension` 的宿主授权绑定门与标准文本签名匹配。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use super::text_extension::{TextExtensionKind, TextSignatureType};

/// 范围扩展绑定的严格短路准入门：先检查宿主授权、Borrow 模式与 Receiver 来源，再按需比较元素类型与源码身份。
pub(crate) fn can_bind_range_extension_by(
    authorized: bool,
    is_borrow_mode: bool,
    is_receiver_origin: bool,
    element_matches: impl FnOnce() -> bool,
    spans_match_source: impl FnOnce() -> bool,
) -> bool {
    authorized && is_borrow_mode && is_receiver_origin && element_matches() && spans_match_source()
}

/// 文本扩展绑定的严格短路准入门：未授权时绝不检查 receiver span 来源。
pub(crate) fn can_bind_text_extension_by(
    authorized: bool,
    receiver_span_matches_source: impl FnOnce() -> bool,
) -> bool {
    authorized && receiver_span_matches_source()
}

/// 精确校验 4 种受授权 `String` 标准扩展的参数列表与返回类型签名。
/// SPEC-0966 起生产准入不再按签名白名单，只供历史单文件 oracle 与证明使用。
#[cfg_attr(not(any(test, kani)), allow(dead_code))]
pub(crate) fn text_extension_signature_matches(
    kind: TextExtensionKind,
    parameters: &[TextSignatureType],
    result: TextSignatureType,
) -> bool {
    use TextSignatureType::{Bytes, Int, NullableString, String, TextResult};
    match kind {
        TextExtensionKind::ByteLength => parameters.is_empty() && result == Int,
        TextExtensionKind::ToBytes => parameters.is_empty() && result == Bytes,
        TextExtensionKind::SliceBytes => parameters == [Int, Int] && result == TextResult,
        TextExtensionKind::CheckedPlus => parameters == [String] && result == NullableString,
    }
}
