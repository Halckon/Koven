//! F6 Slice 51 共享纯内核：`ownership_checking/loop_no_carry` 8 阶段生命周期状态机与不可逆 `valid` 锁存。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持廉价门槛先判与昂贵状态比较短路。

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

pub(crate) fn transition_claim_by(
    mut state: NoCarryState,
    scope_matches: bool,
    entry_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && matches!(state.phase, NoCarryPhase::Unclaimed)
        && scope_matches
        && entry_matches();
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
    state.valid =
        state.valid && exact && matches!(state.phase, NoCarryPhase::Acquiring) && binding_matches;
    if state.valid {
        state.phase = NoCarryPhase::Live;
    }
    state
}

pub(crate) fn transition_prepare_return_by(
    mut state: NoCarryState,
    exact: bool,
    call_matches: impl FnOnce() -> bool,
    live_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && exact
        && matches!(state.phase, NoCarryPhase::Live)
        && call_matches()
        && live_matches();
    if state.valid {
        state.phase = NoCarryPhase::Returning;
    }
    state
}

pub(crate) fn transition_released_by(
    mut state: NoCarryState,
    ticket_matches: bool,
    index_matches: bool,
    state_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && matches!(state.phase, NoCarryPhase::Returning)
        && ticket_matches
        && index_matches
        && state_matches();
    if state.valid {
        state.phase = NoCarryPhase::Released;
    }
    state
}

pub(crate) fn transition_complete_by(
    mut state: NoCarryState,
    normal: bool,
    ticket_matches: bool,
    index_matches: bool,
    state_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && normal
        && matches!(state.phase, NoCarryPhase::Released)
        && ticket_matches
        && index_matches
        && state_matches();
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

pub(crate) fn transition_removing_by(
    mut state: NoCarryState,
    consumer_count: usize,
    binding_matches: bool,
    last_statement_matches: impl FnOnce() -> bool,
    live_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && matches!(state.phase, NoCarryPhase::Live)
        && state.next == consumer_count
        && binding_matches
        && last_statement_matches()
        && live_matches();
    if state.valid {
        state.phase = NoCarryPhase::Removing;
    }
    state
}

pub(crate) fn transition_removed_by(
    mut state: NoCarryState,
    exact: bool,
    ticket_matches: bool,
    entry_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && exact
        && matches!(state.phase, NoCarryPhase::Removing)
        && ticket_matches
        && entry_matches();
    if state.valid {
        state.phase = NoCarryPhase::Ended;
    }
    state
}

pub(crate) fn transition_close_by(
    mut state: NoCarryState,
    only_normal: bool,
    exact_facts: bool,
    scope_matches: bool,
    normal_matches: impl FnOnce() -> bool,
) -> NoCarryState {
    state.valid = state.valid
        && matches!(state.phase, NoCarryPhase::Ended)
        && only_normal
        && exact_facts
        && scope_matches
        && normal_matches();
    if state.valid {
        state.phase = NoCarryPhase::Closed;
    }
    state
}

pub(crate) fn can_finish_by(
    state: NoCarryState,
    only_normal: bool,
    exact_facts: bool,
    normal_matches: impl FnOnce() -> bool,
) -> bool {
    state.valid
        && matches!(state.phase, NoCarryPhase::Closed)
        && only_normal
        && exact_facts
        && normal_matches()
}
