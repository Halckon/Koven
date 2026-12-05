//! 构建私有 staging 目录归属校验与防误删清理决策纯内核（SPEC-0603）。

/// 私有 staging 目录清理动作。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StagingCleanupAction {
    /// 已解除占用，无需操作。
    AlreadyDisarmed,
    /// 目录已不存在，解除占用即可。
    DisarmMissing,
    /// 路径非目录或 `(dev, ino)` 身份变化，报告异常且绝不删除。
    OwnershipChanged,
    /// 确认仍为本轮独占目录，允许递归删除。
    RemoveDirectory,
}

/// 判定私有 staging 目录清理动作：仅当已持有、存在、为目录且 `(dev, ino)` 完全匹配时允许删除。
#[must_use]
pub const fn decide_staging_cleanup(
    has_directory: bool,
    exists: bool,
    is_dir: bool,
    expected_identity: (u64, u64),
    actual_identity: (u64, u64),
) -> StagingCleanupAction {
    if !has_directory {
        StagingCleanupAction::AlreadyDisarmed
    } else if !exists {
        StagingCleanupAction::DisarmMissing
    } else if !is_dir
        || actual_identity.0 != expected_identity.0
        || actual_identity.1 != expected_identity.1
    {
        StagingCleanupAction::OwnershipChanged
    } else {
        StagingCleanupAction::RemoveDirectory
    }
}
