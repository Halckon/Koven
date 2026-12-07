//! Pure closure-escape write transfer, result state upper bound, and place-projection gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_ownership/field_exchange.rs` (SPEC-0675).

/// Next may-capture state of an affected owner/place after a storage write.
#[must_use]
pub const fn escape_write_next_state(
    prev_may_capture: bool,
    replacement_may_capture: bool,
    whole_root: bool,
    exact_owner: bool,
) -> bool {
    if whole_root && exact_owner {
        replacement_may_capture
    } else {
        prev_may_capture || replacement_may_capture
    }
}

/// Resulting may-capture state of an instruction result bounded by its static type capability.
#[must_use]
pub const fn escape_result_state(
    type_may_contain: bool,
    proof_known: bool,
    proof_may_capture: bool,
) -> bool {
    type_may_contain && (!proof_known || proof_may_capture)
}

/// Whether `Operation::Mutate` constitutes a borrowed-closure escape (only projected places escape).
#[must_use]
pub const fn mutate_place_escapes(is_projected_place: bool, value_may_capture: bool) -> bool {
    is_projected_place && value_may_capture
}

/// Whether a block-parameter place must initially be marked projected.
#[must_use]
pub const fn entry_place_is_projected(has_incoming_edge: bool, self_overlaps: bool) -> bool {
    !has_incoming_edge || !self_overlaps
}

#[cfg(test)]
#[path = "closure_escape_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "closure_escape_gate_kani.rs"]
mod kani_proofs;
