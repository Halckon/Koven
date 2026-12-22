//! Kani bounded verification harnesses for `cleanup` path-prefix budget
//! accounting and overflow safety (ADR-0050 Phase A).
use super::{MAX_PATH_PREFIXES, charge_block_prefixes};
use crate::input::Edge;

#[kani::proof]
fn cleanup_budget_checked_sub_never_underflows() {
    let count: usize = kani::any();
    let mut paths = [count];
    let res = charge_block_prefixes(0, Edge::Return, &mut paths, MAX_PATH_PREFIXES);
    if count <= MAX_PATH_PREFIXES {
        let Ok(remaining) = res else {
            unreachable!("within budget");
        };
        assert!(remaining <= MAX_PATH_PREFIXES);
        assert!(remaining + count == MAX_PATH_PREFIXES);
    } else {
        assert!(res.is_err());
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn cleanup_check_profile_diamond_and_branch_bounded() {
    let split: bool = kani::any();
    let edges = [
        if split {
            Edge::Branch(1, 2)
        } else {
            Edge::Goto(1)
        },
        if split { Edge::Goto(3) } else { Edge::Goto(2) },
        Edge::Goto(3),
        Edge::Return,
    ];
    let mut paths = [1usize, 0, 0, 0];
    let mut budget = MAX_PATH_PREFIXES;
    for id in 0..4 {
        let Ok(next) = charge_block_prefixes(id, edges[id], &mut paths, budget) else {
            unreachable!("4-block DAG fits within 4096 prefix budget");
        };
        budget = next;
    }
    let expected = if split {
        MAX_PATH_PREFIXES - 5
    } else {
        MAX_PATH_PREFIXES - 4
    };
    assert!(budget == expected);
}
