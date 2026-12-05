//! 项目构建输出路径重叠/重入源码发现保护与双文件用户对判定纯内核（SPEC-0606）。

/// 项目输出路径保护检查结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectOutputGuard {
    /// 允许输出到该路径。
    Ok,
    /// 与项目 manifest 或现有源码路径重叠。
    OverlapsInput,
    /// `.ko` 输出落在源码根下，将污染下一次源码发现。
    EntersSourceDiscovery,
}

/// 判定项目输出路径是否安全（`OverlapsInput > EntersSourceDiscovery > Ok`）。
#[must_use]
pub const fn decide_project_output_guard(
    overlaps_manifest: bool,
    overlaps_source: bool,
    is_ko_extension: bool,
    inside_source_root: bool,
) -> ProjectOutputGuard {
    if overlaps_manifest || overlaps_source {
        ProjectOutputGuard::OverlapsInput
    } else if is_ko_extension && inside_source_root {
        ProjectOutputGuard::EntersSourceDiscovery
    } else {
        ProjectOutputGuard::Ok
    }
}

/// 判定项目用户源码描述符数量是否构成双文件用户对（`descriptors.len() == 2`）。
#[must_use]
pub const fn project_user_pair_enabled(descriptor_count: usize) -> bool {
    descriptor_count == 2
}
