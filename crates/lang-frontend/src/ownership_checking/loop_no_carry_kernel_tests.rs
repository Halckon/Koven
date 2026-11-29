use super::loop_no_carry_kernel::{
    NoCarryPhase, NoCarryState, allows_acquire, can_finish, transition_acquired, transition_claim,
    transition_close, transition_complete, transition_prepare_return, transition_released,
    transition_removed, transition_removing,
};

#[test]
fn full_lifecycle_happy_path_and_consumer_loop() {
    let s0 = NoCarryState::new(true);
    let s1 = transition_claim(s0, true, true);
    assert!(s1.valid && s1.phase == NoCarryPhase::Acquiring);
    assert!(allows_acquire(s1, true, true, true));

    let s2 = transition_acquired(s1, true, true);
    assert!(s2.valid && s2.phase == NoCarryPhase::Live && s2.next == 0);

    let s3 = transition_prepare_return(s2, true, true, true);
    assert!(s3.valid && s3.phase == NoCarryPhase::Returning);
    let s4 = transition_released(s3, true, true, true, true);
    assert!(s4.valid && s4.phase == NoCarryPhase::Released);
    let s5 = transition_complete(s4, true, true, true, true, true);
    assert!(s5.valid && s5.phase == NoCarryPhase::Live && s5.next == 1);

    let s6 = transition_removing(s5, 1, true, true, true);
    assert!(s6.valid && s6.phase == NoCarryPhase::Removing);
    let s7 = transition_removed(s6, true, true, true);
    assert!(s7.valid && s7.phase == NoCarryPhase::Ended);
    let s8 = transition_close(s7, true, true, true, true);
    assert!(s8.is_closed());
    assert!(can_finish(s8, true, true, true));
}

#[test]
fn invalid_latch_and_next_overflow_rejection() {
    let invalid = transition_claim(NoCarryState::new(true), false, true);
    assert!(!invalid.valid);
    assert!(!transition_acquired(invalid, true, true).valid);
    assert!(!can_finish(invalid, true, true, true));

    let at_max = NoCarryState {
        phase: NoCarryPhase::Released,
        valid: true,
        next: usize::MAX,
    };
    let overflowed = transition_complete(at_max, true, true, true, true, true);
    assert!(!overflowed.valid);
}
