use crate::call_abi_arity::{
    CalleeResultShape, DirectResultBindingCheck, check_call_arity, check_direct_result_binding,
    is_valid_borrow_source_slot,
};

#[kani::proof]
fn verify_codegen_direct_result_multiple_precedence_full_usize() {
    let idx: u8 = kani::any();
    kani::assume(idx < 4);
    let shape = match idx {
        0 => CalleeResultShape::Void,
        1 => CalleeResultShape::Value,
        2 => CalleeResultShape::BorrowAddress,
        _ => CalleeResultShape::RangeCarrier,
    };
    let count: usize = kani::any();
    let res = check_direct_result_binding(shape, count);
    if count >= 2 {
        assert!(res == DirectResultBindingCheck::MultipleResults);
    }
    assert!(
        (res == DirectResultBindingCheck::OkVoid)
            == (shape == CalleeResultShape::Void && count == 0)
    );
    assert!(
        (res == DirectResultBindingCheck::OkValue)
            == (shape == CalleeResultShape::Value && count == 1)
    );
}

#[kani::proof]
fn verify_codegen_borrow_source_slot_bounds_full_usize() {
    let src: usize = kani::any();
    let n: usize = kani::any();
    let is_loan: bool = kani::any();
    let matches: bool = kani::any();
    assert!(
        is_valid_borrow_source_slot(src, n, is_loan, matches) == (src < n && is_loan && matches)
    );
}

#[kani::proof]
fn verify_codegen_call_arity_full_usize() {
    let p: usize = kani::any();
    let a: usize = kani::any();
    assert!(check_call_arity(p, a) == (p == a));
}
