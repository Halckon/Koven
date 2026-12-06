use super::deinit_signature_gate::{is_valid_deinit_contract, is_valid_deinit_signature};

#[test]
fn deinit_signature_gate_examples() {
    assert!(is_valid_deinit_signature(true, true, 0, false));
    assert!(!is_valid_deinit_signature(false, true, 0, false));
    assert!(!is_valid_deinit_signature(true, false, 0, false));
    assert!(!is_valid_deinit_signature(true, true, 1, false));
    assert!(!is_valid_deinit_signature(true, true, 0, true));
    assert!(is_valid_deinit_contract(true, true, 0, false, true));
    assert!(!is_valid_deinit_contract(true, true, 0, false, false));
}
