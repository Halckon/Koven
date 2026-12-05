use crate::artifact_staging::{StagingCleanupAction, decide_staging_cleanup};

#[kani::proof]
fn verify_cli_artifact_staging_never_removes_foreign_owner_full_u64() {
    let has_dir: bool = kani::any();
    let exists: bool = kani::any();
    let is_dir: bool = kani::any();
    let exp_dev: u64 = kani::any();
    let exp_ino: u64 = kani::any();
    let act_dev: u64 = kani::any();
    let act_ino: u64 = kani::any();

    let action = decide_staging_cleanup(
        has_dir,
        exists,
        is_dir,
        (exp_dev, exp_ino),
        (act_dev, act_ino),
    );
    if !is_dir || act_dev != exp_dev || act_ino != exp_ino {
        assert_ne!(action, StagingCleanupAction::RemoveDirectory);
    }
}

#[kani::proof]
fn verify_cli_artifact_staging_remove_iff_full_u64() {
    let has_dir: bool = kani::any();
    let exists: bool = kani::any();
    let is_dir: bool = kani::any();
    let exp_dev: u64 = kani::any();
    let exp_ino: u64 = kani::any();
    let act_dev: u64 = kani::any();
    let act_ino: u64 = kani::any();

    let action = decide_staging_cleanup(
        has_dir,
        exists,
        is_dir,
        (exp_dev, exp_ino),
        (act_dev, act_ino),
    );
    assert_eq!(
        action == StagingCleanupAction::RemoveDirectory,
        has_dir && exists && is_dir && act_dev == exp_dev && act_ino == exp_ino
    );
}

#[kani::proof]
fn verify_cli_artifact_staging_disarmed_and_missing_exhaustive() {
    let exists: bool = kani::any();
    let is_dir: bool = kani::any();
    let a: (u64, u64) = (kani::any(), kani::any());
    let b: (u64, u64) = (kani::any(), kani::any());
    assert_eq!(
        decide_staging_cleanup(false, exists, is_dir, a, b),
        StagingCleanupAction::AlreadyDisarmed
    );
    assert_eq!(
        decide_staging_cleanup(true, false, is_dir, a, b),
        StagingCleanupAction::DisarmMissing
    );
}
