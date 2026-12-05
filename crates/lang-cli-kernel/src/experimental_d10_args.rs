//! `kovenc experimental-d10-object` 参数分类、输出路径守卫与退出码纯内核（SPEC-0605）。

/// `experimental-d10-object` 固定 5 参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum D10ObjectArgsKind {
    /// 合法的 `<source.ko> --entry <name> -o <object>` 参数形态。
    Valid,
    /// 其余不合法参数形态。
    InvalidUsage,
}

/// `experimental-d10-object` 输出路径预检结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum D10OutputPathCheck {
    /// 路径合法且目标不存在、不与源码重叠。
    Ok,
    /// 原始目标路径已存在（含悬空符号链接）。
    AlreadyExists,
    /// 末尾组件非普通文件名。
    InvalidName,
    /// 父目录规范化后不是目录。
    ParentNotDir,
    /// 规范化后与源码路径重叠。
    OverlapsSource,
    /// 规范化后的最终路径已存在。
    ResolvedExists,
}

/// 分类 `experimental-d10-object` 固定 5 参数形态。
#[must_use]
pub const fn classify_d10_object_args(
    argc: usize,
    entry_flag_ok: bool,
    output_flag_ok: bool,
    values_valid: bool,
) -> D10ObjectArgsKind {
    if argc == 5 && entry_flag_ok && output_flag_ok && values_valid {
        D10ObjectArgsKind::Valid
    } else {
        D10ObjectArgsKind::InvalidUsage
    }
}

/// 判定 `experimental-d10-object` 失败退出码：前端诊断为 `1`，操作/用法错误为 `2`。
#[must_use]
pub const fn d10_failure_exit_code(is_frontend_diagnostics: bool) -> u8 {
    if is_frontend_diagnostics { 1 } else { 2 }
}

/// 按严格顺序校验输出路径：`AlreadyExists > InvalidName > ParentNotDir > OverlapsSource > ResolvedExists > Ok`。
#[must_use]
pub const fn d10_output_path_guard(
    initial_exists: bool,
    has_normal_name: bool,
    parent_is_dir: bool,
    overlaps_source: bool,
    resolved_exists: bool,
) -> D10OutputPathCheck {
    if initial_exists {
        D10OutputPathCheck::AlreadyExists
    } else if !has_normal_name {
        D10OutputPathCheck::InvalidName
    } else if !parent_is_dir {
        D10OutputPathCheck::ParentNotDir
    } else if overlaps_source {
        D10OutputPathCheck::OverlapsSource
    } else if resolved_exists {
        D10OutputPathCheck::ResolvedExists
    } else {
        D10OutputPathCheck::Ok
    }
}
