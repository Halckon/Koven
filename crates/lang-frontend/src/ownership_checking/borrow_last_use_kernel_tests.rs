use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::parser::BinaryOperator;

use super::borrow_last_use_kernel::{
    compute_dead_bindings, is_supported_straight_line_binary_op, should_propagate_parent_live_by,
    should_record_after_statement,
};

thread_local! {
    static KEY_COMPARISONS: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CountingKey(u32);

impl PartialOrd for CountingKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CountingKey {
    fn cmp(&self, other: &Self) -> Ordering {
        KEY_COMPARISONS.with(|c| c.set(c.get() + 1));
        self.0.cmp(&other.0)
    }
}

#[test]
fn liveness_seed_propagation_and_dead_partition() {
    let mut called = false;
    assert!(!should_propagate_parent_live_by(
        || false,
        || {
            called = true;
            true
        }
    ));
    assert!(!called);
    assert!(should_propagate_parent_live_by(|| true, || true));
    assert!(!should_propagate_parent_live_by(|| true, || false));

    let active: BTreeSet<u32> = [1, 2, 3, 4].into_iter().collect();
    let inherited: BTreeSet<u32> = [1].into_iter().collect();
    let future: BTreeSet<u32> = [3].into_iter().collect();
    // 3's parent is 2 (in active), so 1, 2, 3 are live and only 4 is dead.
    let dead = compute_dead_bindings(&active, &inherited, &future, |b| (b == 3).then_some(2));
    assert_eq!(dead, [4].into_iter().collect());
}

#[test]
fn dead_bindings_preserves_btreeset_intersection_difference_comparison_budget() {
    let active: BTreeSet<CountingKey> = (0..2048).map(CountingKey).collect();
    let inherited: BTreeSet<CountingKey> = (0..2048).step_by(4).map(CountingKey).collect();
    let future: BTreeSet<CountingKey> = (0..2048).step_by(3).map(CountingKey).collect();

    KEY_COMPARISONS.with(|c| c.set(0));
    let dead = compute_dead_bindings(&active, &inherited, &future, |_| None);
    let comparisons = KEY_COMPARISONS.with(Cell::get);

    // All keys not divisible by 3 or 4 are dead.
    let expected_dead = (0..2048).filter(|k| k % 3 != 0 && k % 4 != 0).count();
    assert_eq!(dead.len(), expected_dead);
    // BTreeSet::intersection/difference stays near ~15k comparisons (vs ~127k with per-item contains).
    assert!(
        comparisons < 30_000,
        "expected ordered set operations (< 30,000 comparisons), got {comparisons}"
    );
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
