use crate::inout_alias_disjointness::{
    can_activate_inout_writeback, is_exclusive_loan_disjoint, is_value_blocked_by_writeback,
    requires_local_root_writeback,
};

#[kani::proof]
fn verify_codegen_inout_loan_disjoint_iff() {
    let same_loan: bool = kani::any();
    let aliases_overlap: bool = kani::any();
    let direct_fields_disjoint: bool = kani::any();
    assert_eq!(
        is_exclusive_loan_disjoint(same_loan, aliases_overlap, direct_fields_disjoint),
        !same_loan && (!aliases_overlap || direct_fields_disjoint)
    );
}

#[kani::proof]
fn verify_codegen_inout_writeback_activation_iff() {
    let move_only: bool = kani::any();
    let param_loan: bool = kani::any();
    let heap_storage: bool = kani::any();
    assert_eq!(
        requires_local_root_writeback(move_only, param_loan, heap_storage),
        move_only && !param_loan && !heap_storage
    );

    let val_ok: bool = kani::any();
    let place_ok: bool = kani::any();
    let pending: bool = kani::any();
    assert_eq!(
        can_activate_inout_writeback(val_ok, place_ok, pending),
        val_ok && place_ok && !pending
    );
}

#[kani::proof]
fn verify_codegen_inout_value_blocked_iff() {
    let has_pending: bool = kani::any();
    let matches_take: bool = kani::any();
    assert_eq!(
        is_value_blocked_by_writeback(has_pending, matches_take),
        has_pending && !matches_take
    );
}
