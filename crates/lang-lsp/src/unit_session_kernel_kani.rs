//! Kani 有界模型检验 harness：验证 `unit_session_kernel` 的 overlay 门禁优先级、版本单调性与磁盘新鲜度路由。

use super::unit_session_kernel::{
    ClosedDocFreshnessAction, OverlayChangeError, OverlayOpenError, check_overlay_change,
    check_overlay_open, classify_closed_doc_freshness,
};

#[kani::proof]
fn verify_lsp_unit_session_overlay_open_precedence() {
    let known: bool = kani::any();
    let open: bool = kani::any();
    let res = check_overlay_open(known, open);
    if !known {
        assert_eq!(res, Err(OverlayOpenError::UnknownUri));
    } else if open {
        assert_eq!(res, Err(OverlayOpenError::DuplicateOpen));
    } else {
        assert_eq!(res, Ok(()));
    }
}

#[kani::proof]
fn verify_lsp_unit_session_overlay_change_full_i32() {
    let current: Option<i32> = kani::any();
    let next: i32 = kani::any();
    let res = check_overlay_change(current, next);
    match current {
        None => assert_eq!(res, Err(OverlayChangeError::Unopened)),
        Some(c) if next <= c => assert_eq!(res, Err(OverlayChangeError::NonIncreasingVersion)),
        Some(_) => assert_eq!(res, Ok(())),
    }
}

#[kani::proof]
fn verify_lsp_unit_session_closed_doc_freshness_exhaustive() {
    let has_overlay: bool = kani::any();
    let is_disk_backed: bool = kani::any();
    let has_file_path: bool = kani::any();
    let path_exists: bool = kani::any();

    let action =
        classify_closed_doc_freshness(has_overlay, is_disk_backed, has_file_path, path_exists);
    if has_overlay {
        assert_eq!(action, ClosedDocFreshnessAction::OpenOverlayFresh);
    } else if has_file_path && (is_disk_backed || path_exists) {
        assert_eq!(action, ClosedDocFreshnessAction::ReadAndCompareDisk);
    } else if !has_file_path && is_disk_backed {
        assert_eq!(action, ClosedDocFreshnessAction::MissingDiskPathStale);
    } else {
        assert_eq!(action, ClosedDocFreshnessAction::VirtualFresh);
    }
}
