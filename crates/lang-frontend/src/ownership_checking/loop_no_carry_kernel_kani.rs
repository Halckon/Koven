//! Kani 有界模型检验 harness：验证 `loop_no_carry_kernel` 的不可逆锁存、溢出拒绝与关闭/完成守卫。

use super::loop_no_carry_kernel::{
    NoCarryPhase, NoCarryState, allows_acquire, can_finish, transition_acquired, transition_claim,
    transition_close, transition_complete, transition_prepare_return, transition_released,
    transition_removed, transition_removing,
};

fn any_phase() -> NoCarryPhase {
    match kani::any::<u8>() & 7 {
        0 => NoCarryPhase::Unclaimed,
        1 => NoCarryPhase::Acquiring,
        2 => NoCarryPhase::Live,
        3 => NoCarryPhase::Returning,
        4 => NoCarryPhase::Released,
        5 => NoCarryPhase::Removing,
        6 => NoCarryPhase::Ended,
        _ => NoCarryPhase::Closed,
    }
}

fn any_state() -> NoCarryState {
    NoCarryState {
        phase: any_phase(),
        valid: kani::any(),
        next: kani::any(),
    }
}

#[kani::proof]
fn verify_no_carry_invalid_latch_absorbing_all_steps() {
    let mut state = any_state();
    state.valid = false;

    let b1: bool = kani::any();
    let b2: bool = kani::any();
    let b3: bool = kani::any();
    let b4: bool = kani::any();
    let b5: bool = kani::any();
    let count: usize = kani::any();

    assert!(!state.is_closed());
    assert!(!allows_acquire(state, b1, b2, b3));
    assert!(!can_finish(state, b1, b2, b3));

    assert!(!transition_claim(state, b1, b2).valid);
    assert!(!transition_acquired(state, b1, b2).valid);
    assert!(!transition_prepare_return(state, b1, b2, b3).valid);
    assert!(!transition_released(state, b1, b2, b3, b4).valid);
    assert!(!transition_complete(state, b1, b2, b3, b4, b5).valid);
    assert!(!transition_removing(state, count, b1, b2, b3).valid);
    assert!(!transition_removed(state, b1, b2, b3).valid);
    assert!(!transition_close(state, b1, b2, b3, b4).valid);
}

#[kani::proof]
fn verify_no_carry_complete_overflow_and_step_full_usize_domain() {
    let state = any_state();
    let normal: bool = kani::any();
    let ticket_matches: bool = kani::any();
    let index_matches: bool = kani::any();
    let actual_matches: bool = kani::any();
    let live_matches: bool = kani::any();

    let next_state = transition_complete(
        state,
        normal,
        ticket_matches,
        index_matches,
        actual_matches,
        live_matches,
    );

    if next_state.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Released);
        assert!(normal && ticket_matches && index_matches && actual_matches && live_matches);
        assert!(state.next < usize::MAX);
        assert_eq!(next_state.next, state.next + 1);
        assert_eq!(next_state.phase, NoCarryPhase::Live);
    }

    if state.next == usize::MAX {
        assert!(!next_state.valid);
    }
}

#[kani::proof]
fn verify_no_carry_consumer_gate_and_close_finish_soundness() {
    let state = any_state();
    let consumer_count: usize = kani::any();
    let b1: bool = kani::any();
    let b2: bool = kani::any();
    let b3: bool = kani::any();
    let b4: bool = kani::any();

    let rem = transition_removing(state, consumer_count, b1, b2, b3);
    if rem.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Live);
        assert_eq!(state.next, consumer_count);
        assert_eq!(rem.phase, NoCarryPhase::Removing);
    }

    let closed = transition_close(state, b1, b2, b3, b4);
    if closed.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Ended);
        assert_eq!(closed.phase, NoCarryPhase::Closed);
        assert!(closed.is_closed());
    }

    if can_finish(state, b1, b2, b3) {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Closed);
        assert!(b1 && b2 && b3);
    }
}
