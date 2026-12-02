//! `kovenc format [--check] <path>` 参数判定与输出状态机纯内核。

/// `kovenc format` 参数解析决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatArgsDecision {
    /// 格式化单文件并输出到 stdout（`[path]`）。
    FormatSingle,
    /// 检查单文件格式是否已规范（`["--check", path]`）。
    CheckSingle,
    /// 首个参数是除 `--check` 外的未知选项。
    UnknownOption,
    /// 其余所有非法参数个数或位置错误。
    ExpectedSinglePath,
}

/// 分类 `kovenc format` 的参数形态。
#[inline]
pub const fn classify_format_args(
    arg_count: usize,
    first_is_option: bool,
    first_is_check: bool,
    second_is_option: bool,
) -> FormatArgsDecision {
    if arg_count == 1 && !first_is_check && !first_is_option {
        FormatArgsDecision::FormatSingle
    } else if arg_count == 2 && first_is_check && !second_is_option {
        FormatArgsDecision::CheckSingle
    } else if arg_count >= 1 && first_is_option && !first_is_check {
        FormatArgsDecision::UnknownOption
    } else {
        FormatArgsDecision::ExpectedSinglePath
    }
}

/// 格式化成功后的输出动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatCheckOutcome {
    /// `--check` 模式下源码无差异（退出码 0，空 stdout）。
    CheckClean,
    /// `--check` 模式下源码存在差异（退出码 1，空 stdout）。
    CheckDiffers,
    /// 普通模式输出格式化后的源码（退出码 0）。
    EmitFormatted,
}

/// 根据是否处于 `--check` 模式及内容是否无变化，返回 `(输出动作, 进程退出码)`。
#[inline]
pub const fn decide_format_outcome(check_mode: bool, unchanged: bool) -> (FormatCheckOutcome, u8) {
    if !check_mode {
        (FormatCheckOutcome::EmitFormatted, 0)
    } else if unchanged {
        (FormatCheckOutcome::CheckClean, 0)
    } else {
        (FormatCheckOutcome::CheckDiffers, 1)
    }
}
