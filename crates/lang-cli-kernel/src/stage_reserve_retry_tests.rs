use crate::stage_reserve_retry::{
    STAGE_RESERVE_MAX_ATTEMPTS, StageReserveAction, classify_stage_reserve_attempt,
};

#[test]
fn stage_reserve_decisions() {
    assert_eq!(STAGE_RESERVE_MAX_ATTEMPTS, 128);
    assert_eq!(
        classify_stage_reserve_attempt(true, false, 0, 128),
        StageReserveAction::Created
    );
    assert_eq!(
        classify_stage_reserve_attempt(false, false, 0, 128),
        StageReserveAction::PropagateError
    );
    assert_eq!(
        classify_stage_reserve_attempt(false, true, 0, 128),
        StageReserveAction::Retry
    );
    assert_eq!(
        classify_stage_reserve_attempt(false, true, 127, 128),
        StageReserveAction::Exhausted
    );
}
