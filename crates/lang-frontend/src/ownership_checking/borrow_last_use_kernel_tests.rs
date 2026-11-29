use crate::parser::BinaryOperator;

use super::borrow_last_use_kernel::{
    is_dead_after_closure, is_supported_straight_line_binary_op, seed_is_live,
    should_propagate_parent_live, should_record_after_statement,
};

#[test]
fn liveness_seed_propagation_and_dead_partition() {
    assert!(seed_is_live(true, true, false));
    assert!(seed_is_live(true, false, true));
    assert!(!seed_is_live(false, true, true));
    assert!(should_propagate_parent_live(true, false));
    assert!(!should_propagate_parent_live(true, true));
    assert!(is_dead_after_closure(true, false));
    assert!(!is_dead_after_closure(true, true));
}

#[test]
fn binary_op_filter_and_after_statement_recording() {
    assert!(!is_supported_straight_line_binary_op(
        BinaryOperator::LogicalAnd
    ));
    assert!(!is_supported_straight_line_binary_op(
        BinaryOperator::LogicalOr
    ));
    assert!(!is_supported_straight_line_binary_op(BinaryOperator::Elvis));
    assert!(is_supported_straight_line_binary_op(BinaryOperator::Add));
    assert!(should_record_after_statement::<u32>(None, 7));
    assert!(should_record_after_statement(Some(7u32), 7));
    assert!(!should_record_after_statement(Some(7u32), 8));
}
