//! P1 / C03 `cleanup::uniform` 与 `cleanup::origins` 菱形合并、多构造点与条件析构契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `uniform_returns`、`conditional_returns`
//! 与 `return_resources` 在直线无条件持有、单源条件持有以及双源 `Init` 菱形合流上的差异与一致性。

use std::collections::BTreeSet;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    GuardedAction, OwnerResources, ResourceId, conditional_returns, return_resources,
    uniform_returns,
};

fn rid(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn owned_lexical() -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable: false,
    }
}

#[test]
fn c03_uniform_and_origins_agree_on_unconditional_straight_line_drop() {
    let input = Input {
        source_len: 40,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![Block {
            statements: vec![Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            }],
            edge: Edge::Return,
            span: sp(0, 16),
        }],
    };
    let checked = analyze(graph::validate(input).expect("valid")).expect("checked straight-line");

    let uniform = uniform_returns(&checked).expect("uniform returns");
    assert_eq!(uniform[&0].len(), 1);
    assert_eq!(
        (uniform[&0][0].owner, uniform[&0][0].resource),
        (0, rid(0, 0))
    );

    let cond = conditional_returns(&checked).expect("conditional returns");
    assert_eq!(cond[&0], vec![GuardedAction::Always(uniform[&0][0])]);

    let orig = return_resources(&checked).expect("origin resources");
    assert_eq!(
        orig[&0],
        vec![OwnerResources {
            owner: 0,
            always_owned: true,
            origins: BTreeSet::from([rid(0, 0)]),
        }]
    );
}

#[test]
fn c03_conditional_single_init_diamond_yields_if_owned_and_rejects_uniform() {
    // 左臂（block 1）初始化 slot 0，右臂（block 2）为空，出口（block 3）返回。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(10, 14),
                }],
                edge: Edge::Goto(3),
                span: sp(10, 18),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(20, 24),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(26, 32),
            },
        ],
    };
    let checked =
        analyze(graph::validate(input).expect("valid")).expect("checked conditional diamond");

    assert!(matches!(
        uniform_returns(&checked),
        Err(Failure::Unsupported(_))
    ));

    let cond = conditional_returns(&checked).expect("conditional diamond");
    assert_eq!(cond[&3].len(), 1);
    match cond[&3][0] {
        GuardedAction::IfOwned(action) => {
            assert_eq!((action.owner, action.resource), (0, rid(1, 0)))
        }
        other => panic!("expected IfOwned, got {other:?}"),
    }

    let orig = return_resources(&checked).expect("origins diamond");
    assert_eq!(
        orig[&3],
        vec![OwnerResources {
            owner: 0,
            always_owned: false,
            origins: BTreeSet::from([rid(1, 0)]),
        }]
    );
}

#[test]
fn c03_two_init_sites_diamond_tracks_both_origins_and_rejects_uniform_and_conditional() {
    // 两臂分别初始化 slot 0（(1, 0) 与 (2, 0)），出口（block 3）always_owned 为 true 且来源为集合。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(10, 14),
                }],
                edge: Edge::Goto(3),
                span: sp(10, 18),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(20, 24),
                }],
                edge: Edge::Goto(3),
                span: sp(20, 28),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(30, 36),
            },
        ],
    };
    let checked =
        analyze(graph::validate(input).expect("valid")).expect("checked two-init diamond");

    assert!(matches!(
        uniform_returns(&checked),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        conditional_returns(&checked),
        Err(Failure::Unsupported(_))
    ));

    let orig = return_resources(&checked).expect("two-init origins");
    assert_eq!(
        orig[&3],
        vec![OwnerResources {
            owner: 0,
            always_owned: true,
            origins: BTreeSet::from([rid(1, 0), rid(2, 0)]),
        }]
    );
}
