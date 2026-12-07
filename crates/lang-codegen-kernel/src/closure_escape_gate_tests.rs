use super::*;

#[test]
fn closure_escape_gates_enforce_overwrite_and_type_bounds() {
    assert!(!escape_write_next_state(true, false, true, true));
    assert!(escape_write_next_state(true, false, true, false));
    assert!(escape_write_next_state(true, false, false, true));
    assert!(!escape_result_state(false, false, true));
    assert!(escape_result_state(true, false, false));
    assert!(!escape_result_state(true, true, false));
    assert!(mutate_place_escapes(true, true));
    assert!(!mutate_place_escapes(false, true));
    assert!(entry_place_is_projected(false, true));
    assert!(!entry_place_is_projected(true, true));
}
