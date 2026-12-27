use super::ssa_verify_type_rules::{
    CallableSignatureShapeError, MapKeyKind, check_callable_signature_shape,
    check_callable_signature_shape_flags, is_supported_map_key_kind, is_valid_integer_bits,
    map_key_requires_member_check,
};

#[kani::proof]
fn verify_codegen_valid_int_bits_full_u16() {
    let bits: u16 = kani::any();
    assert_eq!(is_valid_integer_bits(bits), (1..=128).contains(&bits));
}

#[kani::proof]
fn verify_codegen_callable_sig_shape_full_usize() {
    let return_count: usize = kani::any();
    let never_returns: bool = kani::any();
    let res = check_callable_signature_shape(return_count, never_returns);
    let flags = check_callable_signature_shape_flags(return_count, never_returns);
    assert_eq!(flags.too_many_returns, return_count > 1);
    assert_eq!(
        flags.never_returns_with_result,
        never_returns && return_count > 0
    );
    if return_count > 1 {
        assert_eq!(res, Err(CallableSignatureShapeError::TooManyReturns));
    } else if never_returns && return_count > 0 {
        assert_eq!(
            res,
            Err(CallableSignatureShapeError::NeverReturnsWithResult)
        );
    } else {
        assert_eq!(res, Ok(()));
    }
}

#[kani::proof]
fn verify_codegen_map_key_kind_exhaustive() {
    let kind: u8 = kani::any();
    kani::assume(kind < 9);
    let k = match kind {
        0 => MapKeyKind::StringOwner,
        1 => MapKeyKind::Boolean,
        2 => MapKeyKind::Char,
        3 => MapKeyKind::SignedInt32,
        4 => MapKeyKind::OtherMachineInteger,
        5 => MapKeyKind::StructuralComposite,
        6 => MapKeyKind::Nullable,
        7 => MapKeyKind::Unit,
        _ => MapKeyKind::Other,
    };
    assert_eq!(is_supported_map_key_kind(k), kind < 8);
    assert_eq!(map_key_requires_member_check(k), kind == 5 || kind == 6);
}
