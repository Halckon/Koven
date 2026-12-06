use crate::call_abi_arity::{
    CalleeResultShape, DirectResultBindingCheck, check_call_arity, check_direct_result_binding,
    is_valid_borrow_source_slot,
};

#[test]
fn direct_result_and_borrow_source_checks() {
    assert_eq!(
        check_direct_result_binding(CalleeResultShape::Void, 0),
        DirectResultBindingCheck::OkVoid
    );
    assert_eq!(
        check_direct_result_binding(CalleeResultShape::Value, 1),
        DirectResultBindingCheck::OkValue
    );
    assert_eq!(
        check_direct_result_binding(CalleeResultShape::Void, 2),
        DirectResultBindingCheck::MultipleResults
    );
    assert_eq!(
        check_direct_result_binding(CalleeResultShape::BorrowAddress, 1),
        DirectResultBindingCheck::ResultRoleMismatch
    );
    assert!(is_valid_borrow_source_slot(0, 2, true, true));
    assert!(!is_valid_borrow_source_slot(2, 2, true, true));
    assert!(!is_valid_borrow_source_slot(0, 2, false, true));
    assert!(check_call_arity(3, 3));
    assert!(!check_call_arity(2, 3));
}
