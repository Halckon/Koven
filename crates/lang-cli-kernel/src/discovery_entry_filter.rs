//! 项目源码发现目录项路由与源码根逃逸守卫纯内核（SPEC-0607）。

/// 目录遍历单条目动作。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoveryEntryAction {
    /// 跳过符号链接、非 `.ko` 文件或特殊文件。
    Skip,
    /// 将子目录加入遍历队列。
    RecurseDirectory,
    /// 收集 `.ko` 源码文件。
    CollectSourceFile,
}

/// 判定项目源码发现中单个目录项的路由动作（`symlink > dir > (file && .ko) > skip`）。
#[must_use]
pub const fn classify_discovery_entry(
    is_symlink: bool,
    is_dir: bool,
    is_file: bool,
    is_ko_ext: bool,
) -> DiscoveryEntryAction {
    if is_symlink {
        DiscoveryEntryAction::Skip
    } else if is_dir {
        DiscoveryEntryAction::RecurseDirectory
    } else if is_file && is_ko_ext {
        DiscoveryEntryAction::CollectSourceFile
    } else {
        DiscoveryEntryAction::Skip
    }
}

/// 判定规范化源码路径是否同时约束在项目目录与当前源码根之内。
#[must_use]
pub const fn source_confined_to_root(in_project_dir: bool, in_source_root: bool) -> bool {
    in_project_dir && in_source_root
}
