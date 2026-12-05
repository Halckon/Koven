//! 单文件 bootstrap 路径两两互斥与产物预检优先级纯内核（SPEC-0599）。

/// 单文件 bootstrap 路径预检结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BootstrapPathCheck {
    /// 三个路径两两互异且两个输出路径均不存在。
    Ok,
    /// `source`、`object`、`executable` 存在任意重叠。
    InvalidPaths,
    /// 目标对象文件已存在。
    ObjectExists,
    /// 目标可执行文件已存在。
    ExecutableExists,
}

/// 判定 `source`、`object`、`executable` 是否两两互异。
#[must_use]
pub const fn bootstrap_paths_pairwise_distinct(
    src_eq_obj: bool,
    src_eq_exe: bool,
    obj_eq_exe: bool,
) -> bool {
    !(src_eq_obj || src_eq_exe || obj_eq_exe)
}

/// 按严格优先级校验单文件 bootstrap 路径：`InvalidPaths > ObjectExists > ExecutableExists > Ok`。
#[must_use]
pub const fn bootstrap_validate_state(
    src_eq_obj: bool,
    src_eq_exe: bool,
    obj_eq_exe: bool,
    obj_exists: bool,
    exe_exists: bool,
) -> BootstrapPathCheck {
    if !bootstrap_paths_pairwise_distinct(src_eq_obj, src_eq_exe, obj_eq_exe) {
        BootstrapPathCheck::InvalidPaths
    } else if obj_exists {
        BootstrapPathCheck::ObjectExists
    } else if exe_exists {
        BootstrapPathCheck::ExecutableExists
    } else {
        BootstrapPathCheck::Ok
    }
}
