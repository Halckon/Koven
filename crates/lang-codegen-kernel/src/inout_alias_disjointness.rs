//! Pure call-time exclusive loan disjointness and MoveOnly inout writeback gates.

/// Returns `true` iff an exclusive `inout` loan argument is disjoint from another call loan.
pub const fn is_exclusive_loan_disjoint(
    same_loan: bool,
    aliases_overlap: bool,
    direct_fields_disjoint: bool,
) -> bool {
    !same_loan && (!aliases_overlap || direct_fields_disjoint)
}

/// Returns `true` iff an exclusive `inout` loan requires local `RootPlace` snapshot writeback.
pub const fn requires_local_root_writeback(
    target_is_move_only: bool,
    is_param_loan: bool,
    uses_heap_storage: bool,
) -> bool {
    target_is_move_only && !is_param_loan && !uses_heap_storage
}

/// Returns `true` iff local `MoveOnly` `inout` writeback can be activated for an owner root.
pub const fn can_activate_inout_writeback(
    value_available: bool,
    place_available: bool,
    already_pending_writeback: bool,
) -> bool {
    value_available && place_available && !already_pending_writeback
}

/// Returns `true` iff an instruction reading an owner value is blocked by a pending `inout` writeback.
pub const fn is_value_blocked_by_writeback(
    has_pending_writeback: bool,
    pending_place_matches_take: bool,
) -> bool {
    has_pending_writeback && !pending_place_matches_take
}
