//! F6 Slice 51 共享纯内核：`ownership_checking/loop_no_carry` 8 阶段生命周期状态机与不可逆 `valid` 锁存。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，不改变任何既有行为。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoCarryPhase {
    Unclaimed,
    Acquiring,
    Live,
    Returning,
    Released,
    Removing,
    Ended,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NoCarryState {
    pub(crate) phase: NoCarryPhase,
    pub(crate) valid: bool,
    pub(crate) next: usize,
}

impl NoCarryState {
    pub(crate) const fn new(valid: bool) -> Self {
        Self {
            phase: NoCarryPhase::Unclaimed,
            valid,
            next: 0,
        }
    }

    pub(crate) const fn is_closed(self) -> bool {
        self.valid && matches!(self.phase, NoCarryPhase::Closed)
    }
}

pub(crate) const fn transition_claim(
    mut state: NoCarryState,
    scope_matches: bool,
    entry_matches: bool,
) -> NoCarryState {
    state.valid &= matches!(state.phase, NoCarryPhase::Unclaimed) && scope_matches && entry_matches;
    if state.valid {
        state.phase = NoCarryPhase::Acquiring;
    }
    state
}

pub(crate) const fn allows_acquire(
    state: NoCarryState,
    binding_matches: bool,
    initializer_matches: bool,
    marker_matches: bool,
) -> bool {
    state.valid
        && matches!(state.phase, NoCarryPhase::Acquiring)
        && binding_matches
        && initializer_matches
        && marker_matches
}

pub(crate) const fn transition_acquired(
    mut state: NoCarryState,
    exact: bool,
    binding_matches: bool,
) -> NoCarryState {
    state.valid &= exact && matches!(state.phase, NoCarryPhase::Acquiring) && binding_matches;
    if state.valid {
        state.phase = NoCarryPhase::Live;
    }
    state
}

pub(crate) const fn transition_prepare_return(
    mut state: NoCarryState,
    exact: bool,
    call_matches: bool,
    live_matches: bool,
) -> NoCarryState {
    state.valid &=
        exact && matches!(state.phase, NoCarryPhase::Live) && call_matches && live_matches;
    if state.valid {
        state.phase = NoCarryPhase::Returning;
    }
    state
}

pub(crate) const fn transition_released(
    mut state: NoCarryState,
    ticket_matches: bool,
    index_matches: bool,
    expected_matches: bool,
    live_matches: bool,
) -> NoCarryState {
    state.valid &= matches!(state.phase, NoCarryPhase::Returning)
        && ticket_matches
        && index_matches
        && expected_matches
        && live_matches;
    if state.valid {
        state.phase = NoCarryPhase::Released;
    }
    state
}

pub(crate) const fn transition_complete(
    mut state: NoCarryState,
    normal: bool,
    ticket_matches: bool,
    index_matches: bool,
    actual_matches: bool,
    live_matches: bool,
) -> NoCarryState {
    state.valid &= normal
        && matches!(state.phase, NoCarryPhase::Released)
        && ticket_matches
        && index_matches
        && actual_matches
        && live_matches;
    if state.valid {
        if let Some(next) = state.next.checked_add(1) {
            state.next = next;
            state.phase = NoCarryPhase::Live;
        } else {
            state.valid = false;
        }
    }
    state
}

pub(crate) const fn transition_removing(
    mut state: NoCarryState,
    consumer_count: usize,
    binding_matches: bool,
    live_matches: bool,
    last_statement_matches: bool,
) -> NoCarryState {
    state.valid &= matches!(state.phase, NoCarryPhase::Live)
        && state.next == consumer_count
        && binding_matches
        && live_matches
        && last_statement_matches;
    if state.valid {
        state.phase = NoCarryPhase::Removing;
    }
    state
}

pub(crate) const fn transition_removed(
    mut state: NoCarryState,
    exact: bool,
    ticket_matches: bool,
    entry_matches: bool,
) -> NoCarryState {
    state.valid &=
        exact && matches!(state.phase, NoCarryPhase::Removing) && ticket_matches && entry_matches;
    if state.valid {
        state.phase = NoCarryPhase::Ended;
    }
    state
}

pub(crate) const fn transition_close(
    mut state: NoCarryState,
    only_normal: bool,
    exact_facts: bool,
    normal_matches: bool,
    scope_matches: bool,
) -> NoCarryState {
    state.valid &= matches!(state.phase, NoCarryPhase::Ended)
        && only_normal
        && exact_facts
        && normal_matches
        && scope_matches;
    if state.valid {
        state.phase = NoCarryPhase::Closed;
    }
    state
}

pub(crate) const fn can_finish(
    state: NoCarryState,
    only_normal: bool,
    exact_facts: bool,
    normal_matches: bool,
) -> bool {
    state.valid
        && matches!(state.phase, NoCarryPhase::Closed)
        && only_normal
        && exact_facts
        && normal_matches
}
