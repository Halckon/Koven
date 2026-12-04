//! `kovenc experimental-d10-split-object` 固定 6 参数分类与双源路径互斥纯内核（SPEC-0611）。

/// `experimental-d10-split-object` 参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum D10SplitArgsKind {
    /// 合法的 `<source1.ko> <source2.ko> --entry <name> -o <object>` 6 参数形态。
    Valid,
    /// 其余不合法参数形态。
    InvalidUsage,
}

/// 分类 `experimental-d10-split-object` 固定 6 参数形态。
#[must_use]
pub const fn classify_d10_split_args(
    argc: usize,
    entry_flag_ok: bool,
    output_flag_ok: bool,
    values_valid: bool,
) -> D10SplitArgsKind {
    if argc == 6 && entry_flag_ok && output_flag_ok && values_valid {
        D10SplitArgsKind::Valid
    } else {
        D10SplitArgsKind::InvalidUsage
    }
}

/// 判定双源规范化物理路径是否互异。
#[must_use]
pub const fn split_sources_distinct(same_canonical_path: bool) -> bool {
    !same_canonical_path
}
