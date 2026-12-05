//! `unit_session` 共享纯内核：overlay 生命周期门禁（open/change/close）与已关闭文档磁盘新鲜度路由。
//!
//! 本模块仅包含零堆分配纯函数，供 `unit_session.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// `didOpen` overlay 准入错误（未知 URI 严格优先于重复打开）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlayOpenError {
    UnknownUri,
    DuplicateOpen,
}

#[inline]
pub(crate) const fn check_overlay_open(
    known_uri: bool,
    already_open: bool,
) -> Result<(), OverlayOpenError> {
    if !known_uri {
        return Err(OverlayOpenError::UnknownUri);
    }
    if already_open {
        return Err(OverlayOpenError::DuplicateOpen);
    }
    Ok(())
}

/// `didChange` overlay 版本单调性错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlayChangeError {
    Unopened,
    NonIncreasingVersion,
}

/// 校验 `didChange`：目标 URI 必须已打开且新版本号严格大于当前版本。
#[inline]
pub(crate) const fn check_overlay_change(
    current_version: Option<i32>,
    next_version: i32,
) -> Result<(), OverlayChangeError> {
    match current_version {
        None => Err(OverlayChangeError::Unopened),
        Some(cur) if next_version <= cur => Err(OverlayChangeError::NonIncreasingVersion),
        Some(_) => Ok(()),
    }
}

/// 已关闭文档的磁盘新鲜度检查决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosedDocFreshnessAction {
    /// 处于打开 overlay 状态，直接视为新鲜。
    OpenOverlayFresh,
    /// 需要读取磁盘文件并与快照文本比对。
    ReadAndCompareDisk,
    /// 非磁盘背书的内存/虚拟 URI，无需读盘直接视为新鲜。
    VirtualFresh,
    /// 标记为磁盘背书但无法解析为本地路径，直接判为过期。
    MissingDiskPathStale,
}

#[inline]
pub(crate) const fn classify_closed_doc_freshness(
    has_overlay: bool,
    is_disk_backed: bool,
    has_file_path: bool,
    path_exists: bool,
) -> ClosedDocFreshnessAction {
    if has_overlay {
        return ClosedDocFreshnessAction::OpenOverlayFresh;
    }
    if has_file_path {
        if is_disk_backed || path_exists {
            ClosedDocFreshnessAction::ReadAndCompareDisk
        } else {
            ClosedDocFreshnessAction::VirtualFresh
        }
    } else if is_disk_backed {
        ClosedDocFreshnessAction::MissingDiskPathStale
    } else {
        ClosedDocFreshnessAction::VirtualFresh
    }
}
