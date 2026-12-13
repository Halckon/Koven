//! `kovenc` 顶层子命令路由纯内核（SPEC-0610）。

use crate::cli_args::is_help_command;

/// `kovenc` 顶层子命令路由分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubcommandRoute {
    /// `help` / `--help` / `-h`。
    Help,
    /// `source-set` 子命令。
    SourceSet,
    /// `doc` 子命令。
    Doc,
    /// `format` 子命令。
    Format,
    /// `check` 子命令。
    Check,
    /// `build` 子命令。
    Build,
    /// `run` 子命令。
    Run,
    /// 用户项目测试。
    Test,
    /// 未知子命令。
    Unknown,
    /// 缺失子命令。
    Missing,
}

/// 分类 `kovenc` 顶层子命令名称。
#[must_use]
pub fn classify_subcommand(command: Option<&str>) -> SubcommandRoute {
    let Some(cmd) = command else {
        return SubcommandRoute::Missing;
    };
    if is_help_command(cmd) {
        return SubcommandRoute::Help;
    }
    match cmd {
        "source-set" => SubcommandRoute::SourceSet,
        "doc" => SubcommandRoute::Doc,
        "format" => SubcommandRoute::Format,
        "check" => SubcommandRoute::Check,
        "build" => SubcommandRoute::Build,
        "run" => SubcommandRoute::Run,
        "test" => SubcommandRoute::Test,
        _ => SubcommandRoute::Unknown,
    }
}
