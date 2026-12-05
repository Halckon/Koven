use super::deinit_signature_gate::{is_valid_deinit_contract, is_valid_deinit_signature};

#[kani::proof]
fn verify_codegen_deinit_contract_iff_all_five_full_usize() {
    let is_heap: bool = kani::any();
    let recv_ok: bool = kani::any();
    let ret_cnt: usize = kani::any();
    let never_ret: bool = kani::any();
    let entry_ok: bool = kani::any();
    assert_eq!(
        is_valid_deinit_contract(is_heap, recv_ok, ret_cnt, never_ret, entry_ok),
        is_heap && recv_ok && ret_cnt == 0 && !never_ret && entry_ok
    );
}

#[kani::proof]
fn verify_codegen_deinit_non_heap_rejected_full_usize() {
    let recv_ok: bool = kani::any();
    let ret_cnt: usize = kani::any();
    let never_ret: bool = kani::any();
    assert!(!is_valid_deinit_signature(
        false, recv_ok, ret_cnt, never_ret
    ));
}

#[kani::proof]
fn verify_codegen_deinit_non_empty_return_rejected_full_usize() {
    let is_heap: bool = kani::any();
    let recv_ok: bool = kani::any();
    let ret_cnt: usize = kani::any();
    let never_ret: bool = kani::any();
    kani::assume(ret_cnt > 0);
    assert!(!is_valid_deinit_signature(
        is_heap, recv_ok, ret_cnt, never_ret
    ));
}
