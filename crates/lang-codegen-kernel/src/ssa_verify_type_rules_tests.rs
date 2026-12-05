use super::ssa_verify_type_rules::{
    CallableSignatureShapeError, MapKeyKind, check_callable_signature_shape,
    is_supported_map_key_kind, is_valid_integer_bits,
};

#[test]
fn integer_bits_and_signature_shape_examples() {
    assert!(!is_valid_integer_bits(0));
    assert!(is_valid_integer_bits(1));
    assert!(is_valid_integer_bits(64));
    assert!(is_valid_integer_bits(128));
    assert!(!is_valid_integer_bits(129));

    assert_eq!(check_callable_signature_shape(0, false), Ok(()));
    assert_eq!(check_callable_signature_shape(0, true), Ok(()));
    assert_eq!(check_callable_signature_shape(1, false), Ok(()));
    assert_eq!(
        check_callable_signature_shape(1, true),
        Err(CallableSignatureShapeError::NeverReturnsWithResult)
    );
    assert_eq!(
        check_callable_signature_shape(2, true),
        Err(CallableSignatureShapeError::TooManyReturns)
    );
    assert!(is_supported_map_key_kind(MapKeyKind::SignedInt32));
    assert!(!is_supported_map_key_kind(MapKeyKind::Other));
}
