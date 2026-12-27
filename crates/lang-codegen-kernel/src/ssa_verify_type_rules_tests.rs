use super::ssa_verify_type_rules::{
    CallableSignatureShapeError, CallableSignatureShapeFlags, MapKeyKind,
    check_callable_signature_shape, check_callable_signature_shape_flags,
    is_supported_map_key_kind, is_valid_integer_bits, map_key_requires_member_check,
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
    assert_eq!(
        check_callable_signature_shape_flags(2, true),
        CallableSignatureShapeFlags {
            too_many_returns: true,
            never_returns_with_result: true,
        }
    );
    assert_eq!(
        check_callable_signature_shape_flags(1, true),
        CallableSignatureShapeFlags {
            too_many_returns: false,
            never_returns_with_result: true,
        }
    );
    assert!(is_supported_map_key_kind(MapKeyKind::SignedInt32));
    assert!(is_supported_map_key_kind(MapKeyKind::OtherMachineInteger));
    assert!(is_supported_map_key_kind(MapKeyKind::StructuralComposite));
    assert!(is_supported_map_key_kind(MapKeyKind::Unit));
    assert!(!map_key_requires_member_check(MapKeyKind::Unit));
    assert!(is_supported_map_key_kind(MapKeyKind::Nullable));
    assert!(map_key_requires_member_check(MapKeyKind::Nullable));
    assert!(!is_supported_map_key_kind(MapKeyKind::Other));
    assert!(map_key_requires_member_check(
        MapKeyKind::StructuralComposite
    ));
    assert!(!map_key_requires_member_check(
        MapKeyKind::OtherMachineInteger
    ));
    assert!(!map_key_requires_member_check(MapKeyKind::Other));
}
