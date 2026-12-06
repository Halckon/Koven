use crate::scoped_effect_gate::{
    is_acyclic_visit_complete, is_finite_list_thunk_complete, is_single_unit_exit_header,
};

#[kani::proof]
fn verify_codegen_scoped_single_unit_exit_iff() {
    let block_count: usize = kani::any();
    let never_returns: bool = kani::any();
    let has_receiver: bool = kani::any();
    let return_types_empty: bool = kani::any();
    let has_borrow_return: bool = kani::any();
    let has_carrier_return: bool = kani::any();
    let has_abort: bool = kani::any();
    let return_values_empty: bool = kani::any();
    let expected = block_count == 1
        && !never_returns
        && !has_receiver
        && return_types_empty
        && !has_borrow_return
        && !has_carrier_return
        && !has_abort
        && return_values_empty;
    assert_eq!(
        is_single_unit_exit_header(
            block_count,
            never_returns,
            has_receiver,
            return_types_empty,
            has_borrow_return,
            has_carrier_return,
            has_abort,
            return_values_empty,
        ),
        expected
    );
}

#[kani::proof]
fn verify_codegen_scoped_acyclic_visit_iff() {
    let visited: usize = kani::any();
    let total: usize = kani::any();
    assert_eq!(is_acyclic_visit_complete(visited, total), visited == total);
}

#[kani::proof]
fn verify_codegen_scoped_finite_list_thunk_iff() {
    let called: bool = kani::any();
    let loans_empty: bool = kani::any();
    assert_eq!(
        is_finite_list_thunk_complete(called, loans_empty),
        called && loans_empty
    );
}
