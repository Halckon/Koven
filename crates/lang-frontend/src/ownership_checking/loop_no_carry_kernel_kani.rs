//! Kani 有界模型检验 harness：验证 `loop_no_carry_kernel` 的不可逆锁存、严格短路、溢出拒绝与关闭/完成守卫。

use super::loop_no_carry_kernel::{
    NoCarryPhase, NoCarryState, allows_acquire, can_finish_by, transition_acquired,
    transition_claim_by, transition_close_by, transition_complete_by, transition_prepare_return_by,
    transition_released_by, transition_removed_by, transition_removing_by,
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
    let count: usize = kani::any();
    let mut called = false;
    let mut called2 = false;

    assert!(!state.is_closed());
    assert!(!allows_acquire(state, b1, b2, b3));
    assert!(!can_finish_by(state, b1, b2, || {
        called = true;
        b3
    }));

    assert!(
        !transition_claim_by(state, b1, || {
            called = true;
            b2
        })
        .valid
    );
    assert!(!transition_acquired(state, b1, b2).valid);
    assert!(
        !transition_prepare_return_by(
            state,
            b1,
            || {
                called = true;
                b2
            },
            || {
                called2 = true;
                b3
            }
        )
        .valid
    );
    assert!(
        !transition_released_by(state, b1, b2, || {
            called = true;
            b3
        })
        .valid
    );
    assert!(
        !transition_complete_by(state, b1, b2, b3, || {
            called = true;
            b4
        })
        .valid
    );
    assert!(
        !transition_removing_by(
            state,
            count,
            b1,
            || {
                called = true;
                b2
            },
            || {
                called2 = true;
                b3
            }
        )
        .valid
    );
    assert!(
        !transition_removed_by(state, b1, b2, || {
            called = true;
            b3
        })
        .valid
    );
    assert!(
        !transition_close_by(state, b1, b2, b3, || {
            called = true;
            b4
        })
        .valid
    );
    // valid == false 时绝不调用任何状态比较闭包
    assert!(!called && !called2);
}

#[kani::proof]
fn verify_no_carry_complete_overflow_and_step_full_usize_domain() {
    let state = any_state();
    let normal: bool = kani::any();
    let ticket_matches: bool = kani::any();
    let index_matches: bool = kani::any();
    let state_matches: bool = kani::any();
    let mut called = false;

    let next_state = transition_complete_by(state, normal, ticket_matches, index_matches, || {
        called = true;
        state_matches
    });

    if !state.valid
        || !normal
        || state.phase != NoCarryPhase::Released
        || !ticket_matches
        || !index_matches
    {
        assert!(!called);
    }

    if next_state.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Released);
        assert!(normal && ticket_matches && index_matches && state_matches);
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

    let mut rem_live_called = false;
    let rem = transition_removing_by(
        state,
        consumer_count,
        b1,
        || b2,
        || {
            rem_live_called = true;
            b3
        },
    );
    if !state.valid
        || state.phase != NoCarryPhase::Live
        || state.next != consumer_count
        || !b1
        || !b2
    {
        assert!(!rem_live_called);
    }
    if rem.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Live);
        assert_eq!(state.next, consumer_count);
        assert_eq!(rem.phase, NoCarryPhase::Removing);
    }

    let mut close_eq_called = false;
    let closed = transition_close_by(state, b1, b2, b3, || {
        close_eq_called = true;
        b4
    });
    if !state.valid || state.phase != NoCarryPhase::Ended || !b1 || !b2 || !b3 {
        assert!(!close_eq_called);
    }
    if closed.valid {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Ended);
        assert_eq!(closed.phase, NoCarryPhase::Closed);
        assert!(closed.is_closed());
    }

    let mut finish_eq_called = false;
    if can_finish_by(state, b1, b2, || {
        finish_eq_called = true;
        b3
    }) {
        assert!(state.valid);
        assert_eq!(state.phase, NoCarryPhase::Closed);
        assert!(b1 && b2 && b3);
    } else if !state.valid || state.phase != NoCarryPhase::Closed || !b1 || !b2 {
        assert!(!finish_eq_called);
    }
}
