//! Kani bounded verification harnesses for `cleanup::check_profile` path-prefix
//! budget accounting and overflow safety (ADR-0050 Phase A).
use super::{MAX_PATH_PREFIXES, check_profile};
use crate::input::{Block, Edge, Input, Span, TypeClass};

const SITE: Span = Span { start: 0, end: 1 };

fn empty_block(edge: Edge) -> Block {
    Block {
        statements: Vec::new(),
        edge,
        span: SITE,
    }
}

#[kani::proof]
fn cleanup_budget_checked_sub_never_underflows() {
    let count: usize = kani::any();
    let mut budget = MAX_PATH_PREFIXES;
    let res = budget.checked_sub(count);
    if count <= MAX_PATH_PREFIXES {
        let remaining = res.expect("within budget");
        assert!(remaining <= MAX_PATH_PREFIXES);
        budget = remaining;
        assert_eq!(budget + count, MAX_PATH_PREFIXES);
    } else {
        assert!(res.is_none());
    }
}

#[kani::proof]
fn cleanup_check_profile_diamond_and_branch_bounded() {
    let split: bool = kani::any();
    let blocks = if split {
        vec![
            empty_block(Edge::Branch(1, 2)),
            empty_block(Edge::Goto(3)),
            empty_block(Edge::Goto(3)),
            empty_block(Edge::Return),
        ]
    } else {
        vec![
            empty_block(Edge::Goto(1)),
            empty_block(Edge::Goto(2)),
            empty_block(Edge::Goto(3)),
            empty_block(Edge::Return),
        ]
    };
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: Vec::new(),
        callees: Vec::new(),
        entry: 0,
        blocks,
    };
    assert!(check_profile(&input, &[0, 1, 2, 3]).is_ok());
}
