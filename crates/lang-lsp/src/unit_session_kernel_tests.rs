use super::unit_session_kernel::{
    ClosedDocFreshnessAction, OverlayChangeError, OverlayOpenError, check_overlay_change,
    check_overlay_open, classify_closed_doc_freshness,
};

#[test]
fn overlay_open_and_change_enforce_protocol_gates() {
    assert_eq!(
        check_overlay_open(false, true),
        Err(OverlayOpenError::UnknownUri)
    );
    assert_eq!(
        check_overlay_open(true, true),
        Err(OverlayOpenError::DuplicateOpen)
    );
    assert_eq!(check_overlay_open(true, false), Ok(()));

    assert_eq!(
        check_overlay_change(None, 1),
        Err(OverlayChangeError::Unopened)
    );
    assert_eq!(
        check_overlay_change(Some(5), 5),
        Err(OverlayChangeError::NonIncreasingVersion)
    );
    assert_eq!(
        check_overlay_change(Some(5), 4),
        Err(OverlayChangeError::NonIncreasingVersion)
    );
    assert_eq!(check_overlay_change(Some(5), 6), Ok(()));
}

#[test]
fn closed_doc_freshness_routes_overlay_disk_and_virtual_uris() {
    assert_eq!(
        classify_closed_doc_freshness(true, true, false, false),
        ClosedDocFreshnessAction::OpenOverlayFresh
    );
    assert_eq!(
        classify_closed_doc_freshness(false, true, true, false),
        ClosedDocFreshnessAction::ReadAndCompareDisk
    );
    assert_eq!(
        classify_closed_doc_freshness(false, true, false, false),
        ClosedDocFreshnessAction::MissingDiskPathStale
    );
    assert_eq!(
        classify_closed_doc_freshness(false, false, false, false),
        ClosedDocFreshnessAction::VirtualFresh
    );
}
