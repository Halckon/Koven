//! 单文件 `kovenc build` / `kovenc run` 参数形态分类与项目委派优先级纯内核（SPEC-0601）。

/// 单文件 `kovenc build` 参数形态分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeBuildArgsKind {
    /// 首参为 `--project`，委派给 `project_command::execute_build`。
    DelegateProject,
    /// `<source> -o <executable>`（3 参）。
    SourceOutput,
    /// `<source> --source-root <dir> -o <executable>`（5 参）。
    SourceRootOutput,
    /// `<source> --entry <name> -o <executable>`（5 参）。
    SourceEntryOutput,
    /// `<source> --source-root <dir> --entry <name> -o <executable>`（7 参）。
    SourceRootEntryOutput,
    /// 首参为未知选项。
    UnknownOption,
    /// 其余不合法参数形态。
    InvalidUsage,
}

/// 单文件 `kovenc run`（`--` 之前）参数形态分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRunArgsKind {
    /// 首参为 `--project`，委派给 `project_command::execute_run`。
    DelegateProject,
    /// `<source>`（1 参）。
    SourceOnly,
    /// `<source> --source-root <dir>`（3 参）。
    SourceRoot,
    /// `<source> --entry <name>`（3 参）。
    SourceEntry,
    /// `<source> --source-root <dir> --entry <name>`（5 参）。
    SourceRootEntry,
    /// 首参为未知选项。
    UnknownOption,
    /// 其余不合法参数形态。
    InvalidUsage,
}

/// 分类单文件 `kovenc build` 参数形态。
#[allow(clippy::too_many_arguments)]
#[must_use]
pub const fn classify_native_build_args(
    argc: usize,
    first_is_project: bool,
    first_is_unknown_option: bool,
    valid_7: bool,
    valid_5_root: bool,
    valid_5_entry: bool,
    valid_3: bool,
) -> NativeBuildArgsKind {
    if first_is_project {
        NativeBuildArgsKind::DelegateProject
    } else if argc == 7 && valid_7 {
        NativeBuildArgsKind::SourceRootEntryOutput
    } else if argc == 5 && valid_5_root {
        NativeBuildArgsKind::SourceRootOutput
    } else if argc == 5 && valid_5_entry {
        NativeBuildArgsKind::SourceEntryOutput
    } else if argc == 3 && valid_3 {
        NativeBuildArgsKind::SourceOutput
    } else if argc >= 1 && first_is_unknown_option {
        NativeBuildArgsKind::UnknownOption
    } else {
        NativeBuildArgsKind::InvalidUsage
    }
}

/// 分类单文件 `kovenc run` 参数形态。
#[allow(clippy::too_many_arguments)]
#[must_use]
pub const fn classify_native_run_args(
    argc: usize,
    first_is_project: bool,
    first_is_unknown_option: bool,
    valid_5: bool,
    valid_3_root: bool,
    valid_3_entry: bool,
    valid_1: bool,
) -> NativeRunArgsKind {
    if first_is_project {
        NativeRunArgsKind::DelegateProject
    } else if argc == 5 && valid_5 {
        NativeRunArgsKind::SourceRootEntry
    } else if argc == 3 && valid_3_root {
        NativeRunArgsKind::SourceRoot
    } else if argc == 3 && valid_3_entry {
        NativeRunArgsKind::SourceEntry
    } else if argc == 1 && valid_1 {
        NativeRunArgsKind::SourceOnly
    } else if argc >= 1 && first_is_unknown_option {
        NativeRunArgsKind::UnknownOption
    } else {
        NativeRunArgsKind::InvalidUsage
    }
}
