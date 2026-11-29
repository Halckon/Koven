use super::constant_graph_kernel::{has_self_loop, should_emit_scc_component_by};

#[test]
fn has_self_loop_finds_root_in_successors_without_allocation() {
    assert!(!has_self_loop(0, &[]));
    assert!(!has_self_loop(3, &[0, 1, 2, 4]));
    assert!(has_self_loop(3, &[0, 3, 2]));
    assert!(has_self_loop(usize::MAX, &[0, usize::MAX]));
}

#[test]
fn should_emit_scc_component_short_circuits_self_loop_check() {
    let mut called = false;
    assert!(should_emit_scc_component_by(true, 1, || {
        called = true;
        false
    }));
    assert!(!called);

    assert!(should_emit_scc_component_by(false, 2, || {
        called = true;
        false
    }));
    assert!(!called);

    assert!(!should_emit_scc_component_by(false, 1, || {
        called = true;
        false
    }));
    assert!(called);

    called = false;
    assert!(should_emit_scc_component_by(false, 1, || {
        called = true;
        true
    }));
    assert!(called);
}
