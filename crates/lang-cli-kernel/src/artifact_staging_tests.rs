use crate::artifact_staging::{StagingCleanupAction, decide_staging_cleanup};

#[test]
fn staging_cleanup_protects_foreign_owner_and_non_directories() {
    assert_eq!(
        decide_staging_cleanup(false, true, true, (1, 2), (1, 2)),
        StagingCleanupAction::AlreadyDisarmed
    );
    assert_eq!(
        decide_staging_cleanup(true, false, true, (1, 2), (1, 2)),
        StagingCleanupAction::DisarmMissing
    );
    assert_eq!(
        decide_staging_cleanup(true, true, false, (1, 2), (1, 2)),
        StagingCleanupAction::OwnershipChanged
    );
    assert_eq!(
        decide_staging_cleanup(true, true, true, (1, 2), (1, 3)),
        StagingCleanupAction::OwnershipChanged
    );
    assert_eq!(
        decide_staging_cleanup(true, true, true, (1, 2), (1, 2)),
        StagingCleanupAction::RemoveDirectory
    );
}
