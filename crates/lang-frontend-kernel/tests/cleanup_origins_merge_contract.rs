//! SPEC-1147：`cleanup::return_resources` 在合流、部分持有与多出口下的契约。
use std::collections::BTreeSet;

use lang_frontend_kernel::cleanup::{OwnerResources, ResourceId, return_resources};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

const fn rid(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: span(start, end),
    }
}

fn local(mutable: bool) -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable,
    }
}

fn block(statements: Vec<Statement>, edge: Edge, start: usize, end: usize) -> Block {
    Block {
        statements,
        edge,
        span: span(start, end),
    }
}

#[test]
fn diamond_both_arms_init_merges_origins_and_keeps_always_owned() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![local(true)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Branch(1, 2), 0, 10),
            block(vec![stmt(Op::Init(0), 11, 15)], Edge::Goto(3), 10, 20),
            block(vec![stmt(Op::Init(0), 21, 25)], Edge::Goto(3), 20, 30),
            block(vec![], Edge::Return, 30, 40),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    let res = return_resources(&checked).unwrap();
    assert_eq!(
        res.get(&3).unwrap(),
        &[OwnerResources {
            owner: 0,
            always_owned: true,
            origins: BTreeSet::from([rid(1, 0), rid(2, 0)]),
        }]
    );
}

#[test]
fn diamond_single_arm_init_marks_partial_ownership() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![local(true)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Branch(1, 2), 0, 10),
            block(vec![stmt(Op::Init(0), 11, 15)], Edge::Goto(3), 10, 20),
            block(vec![], Edge::Goto(3), 20, 30),
            block(vec![], Edge::Return, 30, 40),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    let res = return_resources(&checked).unwrap();
    assert_eq!(
        res.get(&3).unwrap(),
        &[OwnerResources {
            owner: 0,
            always_owned: false,
            origins: BTreeSet::from([rid(1, 0)]),
        }]
    );
}

#[test]
fn multi_exit_orders_owners_in_reverse_declaration_order_with_independent_origins() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![local(true), local(true)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(
                vec![stmt(Op::Init(0), 1, 5), stmt(Op::Init(1), 6, 10)],
                Edge::Branch(1, 2),
                0,
                15,
            ),
            // 出口 1 保留两个局部：逆声明序应为 [1, 0]。
            block(vec![], Edge::Return, 15, 25),
            // 出口 2 仅保留局部 0（先移走局部 1）。
            block(vec![stmt(Op::Move(1), 26, 30)], Edge::Return, 25, 35),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    let res = return_resources(&checked).unwrap();
    assert_eq!(
        res.get(&1).unwrap(),
        &[
            OwnerResources {
                owner: 1,
                always_owned: true,
                origins: BTreeSet::from([rid(0, 1)]),
            },
            OwnerResources {
                owner: 0,
                always_owned: true,
                origins: BTreeSet::from([rid(0, 0)]),
            },
        ]
    );
    assert_eq!(
        res.get(&2).unwrap(),
        &[OwnerResources {
            owner: 0,
            always_owned: true,
            origins: BTreeSet::from([rid(0, 0)]),
        }]
    );
}
