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

#[kani::proof]
fn cleanup_charge_block_prefixes_deduplicates_self_branch_and_conserves_counts() {
    let count: usize = (kani::any::<u8>() % 20) as usize;
    let budget: usize = (kani::any::<u8>() % 40) as usize;
    let left: usize = 1 + usize::from(kani::any::<bool>());
    let right: usize = 1 + usize::from(kani::any::<bool>());
    let mut paths = [count, 0usize, 0usize];

    let res = charge_block_prefixes(0, Edge::Branch(left, right), &mut paths, budget);
    if count > budget {
        assert!(res.is_err());
    } else {
        let remaining = res.expect("within budget");
        assert_eq!(remaining + count, budget);
        if left == right {
            assert_eq!(paths[left], count);
            assert_eq!(paths[3 - left], 0);
        } else {
            assert_eq!(paths[left], count);
            assert_eq!(paths[right], count);
        }
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn cleanup_check_effects_rejects_iff_call_has_inout_param() {
    use super::check_effects;
    use crate::input::{Block, Input, Mode, Op, Parameter, Span, Statement};

    let any_mode = || match kani::any::<u8>() % 3 {
        0 => Mode::Shared,
        1 => Mode::Own,
        _ => Mode::Inout,
    };
    let m0 = any_mode();
    let m1 = any_mode();
    let span = Span { start: 0, end: 1 };

    let block = Block {
        statements: vec![Statement {
            op: Op::CallUnit {
                callee: 0,
                reserved_receiver: false,
                arguments: vec![],
            },
            span,
        }],
        edge: Edge::Return,
        span,
    };
    let input = Input {
        source_len: 2,
        types: vec![],
        locals: vec![],
        callees: vec![vec![
            Parameter { ty: 0, mode: m0 },
            Parameter { ty: 0, mode: m1 },
        ]],
        entry: 0,
        blocks: vec![],
    };

    let has_inout = m0 == Mode::Inout || m1 == Mode::Inout;
    assert_eq!(check_effects(&input, &block).is_err(), has_inout);
}

#[kani::proof]
#[kani::unwind(4)]
fn cleanup_owned_arguments_filters_only_own_and_preserves_arg_index() {
    use super::owned_arguments;
    use crate::input::{Argument, Input, Mode, Parameter, Span};

    let any_mode = || match kani::any::<u8>() % 3 {
        0 => Mode::Shared,
        1 => Mode::Own,
        _ => Mode::Inout,
    };
    let m0 = any_mode();
    let m1 = any_mode();
    let span = Span { start: 0, end: 1 };
    let mk_arg = |local| Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    };

    let input = Input {
        source_len: 2,
        types: vec![],
        locals: vec![],
        callees: vec![vec![
            Parameter { ty: 0, mode: m0 },
            Parameter { ty: 0, mode: m1 },
        ]],
        entry: 0,
        blocks: vec![],
    };
    let args = [mk_arg(10), mk_arg(20)];
    let mut iter = owned_arguments(&input, 0, &args);

    match (m0 == Mode::Own, m1 == Mode::Own) {
        (false, false) => {
            assert_eq!(iter.next(), None);
        }
        (true, false) => {
            assert_eq!(iter.next(), Some((0, 10)));
            assert_eq!(iter.next(), None);
        }
        (false, true) => {
            assert_eq!(iter.next(), Some((1, 20)));
            assert_eq!(iter.next(), None);
        }
        (true, true) => {
            assert_eq!(iter.next(), Some((0, 10)));
            assert_eq!(iter.next(), Some((1, 20)));
            assert_eq!(iter.next(), None);
        }
    }
}

#[kani::proof]
fn cleanup_charge_block_prefixes_additive_over_two_predecessors() {
    let c0: usize = (kani::any::<u8>() % 20) as usize;
    let c1: usize = (kani::any::<u8>() % 20) as usize;
    let budget: usize = (kani::any::<u8>() % 50) as usize;
    let mut paths = [c0, c1, 0usize];

    let r0 = charge_block_prefixes(0, Edge::Goto(2), &mut paths, budget);
    if c0 > budget {
        assert!(r0.is_err());
        return;
    }
    let after0 = r0.expect("first predecessor fits");
    assert_eq!(after0 + c0, budget);
    assert_eq!(paths[2], c0);

    let r1 = charge_block_prefixes(1, Edge::Goto(2), &mut paths, after0);
    if c1 > after0 {
        assert!(r1.is_err());
    } else {
        let after1 = r1.expect("second predecessor fits");
        assert_eq!(after1 + c0 + c1, budget);
        assert_eq!(paths[2], c0 + c1);
    }
}

#[kani::proof]
fn cleanup_charge_block_prefixes_zero_count_never_fails_or_changes_budget() {
    let budget: usize = kani::any();
    let edge = match kani::any::<u8>() % 3 {
        0 => Edge::Return,
        1 => Edge::Goto(1),
        _ => Edge::Branch(1, 2),
    };
    let p1: usize = kani::any();
    let p2: usize = kani::any();
    let mut paths = [0usize, p1, p2];

    let remaining = charge_block_prefixes(0, edge, &mut paths, budget)
        .expect("zero prefix count must never exceed budget");
    assert_eq!(remaining, budget);
    assert_eq!(paths[1], p1);
    assert_eq!(paths[2], p2);
}

/// `Edge::Return` 上 `charge_block_prefixes` 仅扣减预算而不修改其他块的路径计数。
#[kani::proof]
fn cleanup_charge_block_prefixes_return_edge_preserves_other_blocks() {
    let count: usize = kani::any();
    let budget: usize = kani::any();
    let p1: usize = kani::any();
    let p2: usize = kani::any();
    let mut paths = [count, p1, p2];

    let res = charge_block_prefixes(0, Edge::Return, &mut paths, budget);
    if count <= budget {
        assert_eq!(res.expect("within budget"), budget - count);
        assert_eq!(paths[1], p1);
        assert_eq!(paths[2], p2);
    } else {
        assert!(res.is_err());
    }
}
