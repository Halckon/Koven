//! F6 Slice 55 共享纯内核：`type_checking/final_admission` 身份准入门、阻断错误扫描与 `check_ownership` 入口身份分类。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

#[cfg(any(test, kani))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OwnershipEntryIdentity {
    Valid,
    MismatchedNameSource,
    MismatchedTypedSource,
    MismatchedAnalysisIdentity,
}

/// 单文件最终类型准入的 4 项严格短路身份门。
#[cfg(any(test, kani))]
pub(crate) fn complete_file_identity_valid_by(
    source_exists: impl FnOnce() -> bool,
    same_source: impl FnOnce() -> bool,
    compatible_names: impl FnOnce() -> bool,
    same_env: impl FnOnce() -> bool,
) -> bool {
    source_exists() && same_source() && compatible_names() && same_env()
}

/// 零分配短路扫描：检查诊断切片中是否存在任一阻断性 Error 诊断。
pub(crate) fn has_blocking_error_by<T>(items: &[T], mut is_error: impl FnMut(&T) -> bool) -> bool {
    let mut i = 0;
    while i < items.len() {
        if is_error(&items[i]) {
            return true;
        }
        i += 1;
    }
    false
}

/// `check_ownership` 入口的严格优先级短路身份门：
/// 名称源码失配 > 类型源码失配 > 分析身份不兼容 > 合法。
#[cfg(any(test, kani))]
pub(crate) fn classify_ownership_entry_identity_by(
    name_source_matches: bool,
    typed_source_matches: bool,
    compatible_with_names: impl FnOnce() -> bool,
) -> OwnershipEntryIdentity {
    if !name_source_matches {
        return OwnershipEntryIdentity::MismatchedNameSource;
    }
    if !typed_source_matches {
        return OwnershipEntryIdentity::MismatchedTypedSource;
    }
    if !compatible_with_names() {
        return OwnershipEntryIdentity::MismatchedAnalysisIdentity;
    }
    OwnershipEntryIdentity::Valid
}
