//! `kovenc check` 参数形态分类与退出码映射纯内核。

/// `kovenc check` 参数解析决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckArgsDecision {
    /// `kovenc check --project <project.toml>`
    ProjectManifest,
    /// `kovenc check <source.ko>`
    SingleSource,
    /// `kovenc check <source.ko> --source-root <dir>`
    SingleSourceWithRoot,
    /// 首个参数为未知 `-...` 选项（既非 `--project` 也非 `--source-root`）。
    UnknownOption,
    /// 其余所有非法参数组合。
    InvalidUsage,
}

/// 分类 `kovenc check` 的参数形态。
#[inline]
#[allow(clippy::too_many_arguments)]
pub const fn classify_check_args(
    arg_count: usize,
    first_is_option: bool,
    first_is_project: bool,
    first_is_source_root: bool,
    second_is_option: bool,
    second_is_source_root: bool,
    third_is_option: bool,
) -> CheckArgsDecision {
    if arg_count == 2 && first_is_project && !second_is_option {
        CheckArgsDecision::ProjectManifest
    } else if arg_count == 1 && !first_is_option {
        CheckArgsDecision::SingleSource
    } else if arg_count == 3 && !first_is_option && second_is_source_root && !third_is_option {
        CheckArgsDecision::SingleSourceWithRoot
    } else if arg_count >= 1 && first_is_option && !first_is_project && !first_is_source_root {
        CheckArgsDecision::UnknownOption
    } else {
        CheckArgsDecision::InvalidUsage
    }
}

/// `kovenc check` 执行结果类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckOutcomeKind {
    /// 无诊断通过。
    Clean,
    /// 存在前端诊断。
    Diagnostics,
    /// 用法错误或运行期错误。
    Operational,
}

/// 将 `kovenc check` 结果类别映射为稳定退出码（0 / 1 / 2）。
#[inline]
pub const fn check_exit_code(outcome: CheckOutcomeKind) -> u8 {
    match outcome {
        CheckOutcomeKind::Clean => 0,
        CheckOutcomeKind::Diagnostics => 1,
        CheckOutcomeKind::Operational => 2,
    }
}
