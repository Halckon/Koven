use super::*;

#[kani::proof]
fn verify_string_literal_bound_and_utf8() {
    let owner: bool = kani::any();
    let len: u64 = kani::any();
    let max_len: u64 = kani::any();
    let utf8: bool = kani::any();
    let res: bool = kani::any();
    let ok = string_literal_contract_holds(owner, len, max_len, utf8, res);
    if len > max_len {
        assert!(!ok);
    }
    if ok {
        assert!(owner && utf8 && res && len <= max_len);
    }
}

#[kani::proof]
fn verify_string_view_role_and_nullable() {
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    let role = match tag {
        0 => StringOperandRole::Value,
        1 => StringOperandRole::SharedLoan,
        2 => StringOperandRole::ExclusiveLoan,
        _ => StringOperandRole::Place,
    };
    let allow_null: bool = kani::any();
    let is_null_str: bool = kani::any();
    let is_str: bool = kani::any();
    let ok = string_view_operand_allowed(role, allow_null, is_null_str, is_str);
    if matches!(role, StringOperandRole::Place) {
        assert!(!ok);
    }
    if matches!(role, StringOperandRole::ExclusiveLoan) && !allow_null {
        assert!(!ok);
    }
}

#[kani::proof]
fn verify_string_from_scalar_and_binary() {
    let res_str: bool = kani::any();
    assert_eq!(
        string_from_scalar_allowed(StringScalarSourceKind::Float32, res_str),
        res_str
    );
    assert_eq!(
        string_from_scalar_allowed(StringScalarSourceKind::Float64, res_str),
        res_str
    );
    assert!(!string_from_scalar_allowed(
        StringScalarSourceKind::Other,
        res_str
    ));
    let valid: bool = kani::any();
    let ret_bool: bool = kani::any();
    let rb: bool = kani::any();
    let rl: bool = kani::any();
    let ok = string_binary_result_allowed(valid, ret_bool, rb, rl);
    if ok {
        assert!(valid);
        assert!(if ret_bool { rb } else { rl });
    }
}
