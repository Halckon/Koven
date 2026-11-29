use super::{
    extension_binding_kernel::{
        can_bind_range_extension_by, can_bind_text_extension_by, text_extension_signature_matches,
    },
    text_extension::{TextExtensionKind, TextSignatureType},
};

#[test]
fn extension_bind_gates_short_circuit_expensive_checks() {
    assert!(!can_bind_range_extension_by(
        false,
        true,
        true,
        || panic!("element_matches must not run when unauthorized"),
        || panic!("spans_match_source must not run when unauthorized"),
    ));
    assert!(!can_bind_range_extension_by(
        true,
        true,
        true,
        || false,
        || panic!("spans_match_source must not run when element_matches fails"),
    ));
    assert!(can_bind_range_extension_by(
        true,
        true,
        true,
        || true,
        || true
    ));

    assert!(!can_bind_text_extension_by(false, || {
        panic!("receiver span check must not run when unauthorized");
    }));
    assert!(can_bind_text_extension_by(true, || true));
}

#[test]
fn text_extension_signatures_match_exact_contract() {
    use TextExtensionKind::*;
    use TextSignatureType::*;
    assert!(text_extension_signature_matches(ByteLength, &[], Int));
    assert!(!text_extension_signature_matches(ByteLength, &[Int], Int));
    assert!(text_extension_signature_matches(ToBytes, &[], Bytes));
    assert!(text_extension_signature_matches(
        SliceBytes,
        &[Int, Int],
        TextResult
    ));
    assert!(!text_extension_signature_matches(
        SliceBytes,
        &[Int],
        TextResult
    ));
    assert!(text_extension_signature_matches(
        CheckedPlus,
        &[String],
        NullableString
    ));
    assert!(!text_extension_signature_matches(
        CheckedPlus,
        &[String],
        Other
    ));
}
