//! `kovenc` 顶层子命令路由与实验特性门控纯内核（SPEC-0610）。

use crate::cli_args::is_help_command;

/// `kovenc` 顶层子命令路由分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubcommandRoute {
    /// `help` / `--help` / `-h`。
    Help,
    /// 实验单源对象命令（仅特性开启时可用）。
    ExperimentalD10Object,
    /// 实验双源对象命令（仅特性开启时可用）。
    ExperimentalD10SplitObject,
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
    /// 未知子命令。
    Unknown,
    /// 缺失子命令。
    Missing,
}

/// 分类 `kovenc` 顶层子命令名称，并遵守实验特性门控 `allow_experimental_d10`。
#[must_use]
pub fn classify_subcommand(command: Option<&str>, allow_experimental_d10: bool) -> SubcommandRoute {
    let Some(cmd) = command else {
        return SubcommandRoute::Missing;
    };
    if is_help_command(cmd) {
        return SubcommandRoute::Help;
    }
    if allow_experimental_d10 {
        if cmd == "experimental-d10-object" {
            return SubcommandRoute::ExperimentalD10Object;
        }
        if cmd == "experimental-d10-split-object" {
            return SubcommandRoute::ExperimentalD10SplitObject;
        }
    }
    match cmd {
        "source-set" => SubcommandRoute::SourceSet,
        "doc" => SubcommandRoute::Doc,
        "format" => SubcommandRoute::Format,
        "check" => SubcommandRoute::Check,
        "build" => SubcommandRoute::Build,
        "run" => SubcommandRoute::Run,
        _ => SubcommandRoute::Unknown,
    }
}
