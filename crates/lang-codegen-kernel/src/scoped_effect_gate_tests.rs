use crate::scoped_effect_gate::{
    is_acyclic_visit_complete, is_finite_list_thunk_complete, is_single_unit_exit_header,
    is_source_packs_certified,
};

#[test]
fn scoped_effect_gate_rules() {
    assert!(is_single_unit_exit_header(
        1, false, false, true, false, false, false, true
    ));
    assert!(!is_single_unit_exit_header(
        2, false, false, true, false, false, false, true
    ));
    assert!(!is_single_unit_exit_header(
        1, false, false, true, false, false, true, true
    ));
    assert!(is_acyclic_visit_complete(4, 4));
    assert!(!is_acyclic_visit_complete(3, 4));
    assert!(is_finite_list_thunk_complete(true, true));
    assert!(!is_finite_list_thunk_complete(true, false));
    assert!(is_source_packs_certified(true));
    assert!(!is_source_packs_certified(false));
}
