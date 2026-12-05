//! `kovenc build/run --project` 固定参数形态分类与清理状态守卫纯内核（SPEC-0590）。

/// `kovenc build --project <manifest> --entry <selector> -o <executable>` 参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectBuildArgsKind {
    /// 满足固定 6 参数形态。
    Valid,
    /// 参数个数、标志位或位置参数不合法。
    InvalidUsage,
}

/// `kovenc run --project <manifest> --entry <selector>`（`--` 之前部分）参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectRunArgsKind {
    /// 满足固定 4 参数形态。
    Valid,
    /// 参数个数、标志位或位置参数不合法。
    InvalidUsage,
}

/// 分类 `kovenc build --project ...` 固定 6 参数形态。
#[must_use]
pub const fn classify_project_build_args(
    argc: usize,
    arg0_is_project: bool,
    arg1_non_option: bool,
    arg2_is_entry: bool,
    arg3_non_option: bool,
    arg4_is_output: bool,
    arg5_non_option: bool,
) -> ProjectBuildArgsKind {
    if argc == 6
        && arg0_is_project
        && arg1_non_option
        && arg2_is_entry
        && arg3_non_option
        && arg4_is_output
        && arg5_non_option
    {
        ProjectBuildArgsKind::Valid
    } else {
        ProjectBuildArgsKind::InvalidUsage
    }
}

/// 分类 `kovenc run --project ...`（`--` 之前）固定 4 参数形态。
#[must_use]
pub const fn classify_project_run_args(
    argc: usize,
    arg0_is_project: bool,
    arg1_non_option: bool,
    arg2_is_entry: bool,
    arg3_non_option: bool,
) -> ProjectRunArgsKind {
    if argc == 4 && arg0_is_project && arg1_non_option && arg2_is_entry && arg3_non_option {
        ProjectRunArgsKind::Valid
    } else {
        ProjectRunArgsKind::InvalidUsage
    }
}

/// 项目模式 `kovenc run` 清理或信号恢复失败时的退出码守卫：
/// 仅在原退出码为 `0` 时升级为 `1`，绝不覆盖已有非零退出码。
#[must_use]
pub const fn status_after_project_cleanup(current_status: u8, cleanup_ok: bool) -> u8 {
    if !cleanup_ok && current_status == 0 {
        1
    } else {
        current_status
    }
}
