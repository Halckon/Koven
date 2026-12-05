//! `kovenc run` 清理失败追加 stderr 换行分隔守卫与长度界纯内核（SPEC-0615）。

/// 判定在现有 `stderr` 后追加新错误行前是否需要补插一个 `\n`。
#[must_use]
pub const fn needs_trailing_newline_before_append(
    stderr_len: usize,
    ends_with_newline: bool,
) -> bool {
    stderr_len > 0 && !ends_with_newline
}

/// 计算追加错误后缀后的精确字节长度（饱和加法避免溢出）。
#[must_use]
pub const fn appended_stderr_len(
    base_len: usize,
    ends_with_newline: bool,
    suffix_len: usize,
) -> usize {
    let sep = if needs_trailing_newline_before_append(base_len, ends_with_newline) {
        1
    } else {
        0
    };
    base_len.saturating_add(sep).saturating_add(suffix_len)
}
