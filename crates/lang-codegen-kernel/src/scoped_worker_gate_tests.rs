use crate::scoped_worker_gate::{scoped_pack_shape_valid, scoped_worker_header_valid};

#[test]
fn scoped_pack_and_worker_gates() {
    assert!(scoped_pack_shape_valid(true, true, false, true, true, true));
    assert!(!scoped_pack_shape_valid(true, true, true, true, true, true));
    assert!(!scoped_pack_shape_valid(
        true, true, false, false, true, true
    ));
    assert!(scoped_worker_header_valid(
        1, false, true, false, false, false, false, false
    ));
    assert!(scoped_worker_header_valid(
        2, true, true, false, false, false, false, false
    ));
    assert!(!scoped_worker_header_valid(
        2, false, true, false, false, false, false, false
    ));
    assert!(!scoped_worker_header_valid(
        1, true, true, true, false, false, false, false
    ));
}
