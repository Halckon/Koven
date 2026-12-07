//! Pure invariant-loop 4-block structure and done-block retirement phase state machine.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify/scoped_owning_callable/invariant_loop.rs` (SPEC-0670).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `DoneBlockOp` for `invariant_loop_phase`.
pub enum DoneBlockOp {
    /// Variant `ProviderBorrowEnd`.
    ProviderBorrowEnd,
    /// Variant `InvokeOwner`.
    InvokeOwner(usize),
    /// Variant `DropOwner`.
    DropOwner(usize),
    /// Variant `ScalarConst`.
    ScalarConst,
    /// Variant `Other`.
    Other,
}

/// Pure decision predicate `is_valid_invariant_loop_shape`.
#[must_use]
pub const fn is_valid_invariant_loop_shape(
    block_count: usize,
    distinct_block_count: usize,
    owner_count: usize,
    back_hits_header: bool,
    return_empty_no_abort: bool,
) -> bool {
    block_count == 4
        && distinct_block_count == 4
        && (owner_count == 1 || owner_count == 2)
        && back_hits_header
        && return_empty_no_abort
}

/// Pure decision predicate `step_done_phase`.
#[must_use]
pub const fn step_done_phase(phase: usize, op: DoneBlockOp) -> Option<usize> {
    match op {
        DoneBlockOp::ProviderBorrowEnd => {
            if phase == 0 {
                Some(1)
            } else {
                None
            }
        }
        DoneBlockOp::InvokeOwner(owner_idx) => {
            if phase > 0 && phase % 2 == 1 && (phase - 1) / 2 == owner_idx {
                phase.checked_add(1)
            } else {
                None
            }
        }
        DoneBlockOp::DropOwner(owner_idx) => {
            if phase > 0 && phase.is_multiple_of(2) && (phase - 1) / 2 == owner_idx {
                phase.checked_add(1)
            } else {
                None
            }
        }
        DoneBlockOp::ScalarConst => Some(phase),
        DoneBlockOp::Other => None,
    }
}

/// Pure decision predicate `is_done_phase_complete`.
#[must_use]
pub const fn is_done_phase_complete(phase: usize, owner_count: usize) -> bool {
    match owner_count.checked_mul(2) {
        Some(doubled) => match doubled.checked_add(1) {
            Some(expected) => phase == expected,
            None => false,
        },
        None => false,
    }
}

#[cfg(test)]
#[path = "invariant_loop_phase_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "invariant_loop_phase_kani.rs"]
mod kani_proofs;
