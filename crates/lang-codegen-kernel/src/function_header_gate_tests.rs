use super::*;

#[test]
fn function_header_and_non_null_gates_enforce_structural_contracts() {
    assert!(is_valid_instance_receiver(false, true));
    assert!(!is_valid_instance_receiver(true, true));
    assert!(is_valid_never_returns_header(true, 0, false, false));
    assert!(!is_valid_never_returns_header(true, 1, false, false));
    assert!(!is_valid_never_returns_header(true, 0, true, false));
    assert!(is_valid_normal_return_terminator(false, false, 1, 1));
    assert!(!is_valid_normal_return_terminator(true, false, 1, 1));
    assert!(is_valid_non_null_edge_arity(3, 2));
    assert!(!is_valid_non_null_edge_arity(2, 2));
    assert!(!is_proof_closed_non_null_edge(true, true, true, true));
    assert!(is_proof_closed_non_null_edge(true, false, true, true));
    assert!(!is_proof_closed_non_null_edge(true, false, true, false));
}
