//! `cleanup::uniform_returns` 与 `cleanup::conditional_returns` 契约验证（SPEC-1130）。

use std::collections::BTreeMap;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, GuardedAction, ResourceId, conditional_returns, plan, uniform_returns,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const S: Span = Span { start: 0, end: 8 };

fn dag(locals: usize, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            };
            locals
        ],
        entry: 0,
        blocks,
    }
}

fn check(input: Input) -> lang_frontend_kernel::ownership::Checked {
    let validated = validate(input).expect("graph should validate");
    analyze(validated).expect("ownership analysis should succeed")
}

#[test]
fn uniform_and_conditional_agree_with_plan_on_same_init_diamond() {
    let input = dag(
        2,
        vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Init(1),
                        span: S,
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    let checked = check(input);
    let uniform = uniform_returns(&checked).expect("uniform should succeed");
    let conditional = conditional_returns(&checked).expect("conditional should succeed");
    let full_plan = plan(&checked).expect("plan should succeed");

    // 逆声明序：owner 1 先于 owner 0。
    let expected_actions = vec![
        Action {
            owner: 1,
            resource: ResourceId {
                block: 0,
                init_index: 1,
            },
        },
        Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        },
    ];
    assert_eq!(uniform, BTreeMap::from([(3, expected_actions.clone())]));
    assert_eq!(
        conditional,
        BTreeMap::from([(
            3,
            expected_actions
                .iter()
                .copied()
                .map(GuardedAction::Always)
                .collect(),
        )])
    );
    for actions in full_plan.values() {
        assert_eq!(actions, &expected_actions);
    }
}

#[test]
fn partial_move_yields_if_owned_for_conditional_and_rejects_uniform() {
    let input = dag(
        2,
        vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Init(1),
                        span: S,
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: S,
                }],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    let checked = check(input);
    assert_eq!(
        uniform_returns(&checked),
        Err(Failure::Unsupported("return cleanup depends on the path"))
    );
    let conditional =
        conditional_returns(&checked).expect("conditional should handle partial move");
    assert_eq!(
        conditional,
        BTreeMap::from([(
            3,
            vec![
                GuardedAction::Always(Action {
                    owner: 1,
                    resource: ResourceId {
                        block: 0,
                        init_index: 1,
                    },
                }),
                GuardedAction::IfOwned(Action {
                    owner: 0,
                    resource: ResourceId {
                        block: 0,
                        init_index: 0,
                    },
                }),
            ],
        )])
    );
}

#[test]
fn distinct_inits_merged_with_empty_arm_remain_multiple_and_unsupported() {
    // 0 -> (1 | 2), 1: Init(0), 2 -> (3 | 4), 3: Init(0), 4: empty; 1,3,4 -> 5(Return)
    let input = dag(
        1,
        vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Goto(5),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(3, 4),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Goto(5),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(5),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    let checked = check(input);
    assert!(matches!(
        uniform_returns(&checked),
        Err(Failure::Unsupported(_))
    ));
    assert_eq!(
        conditional_returns(&checked),
        Err(Failure::Unsupported(
            "return has multiple resource identities for an owner"
        ))
    );
}

#[test]
fn multiple_return_blocks_are_summarized_independently_and_ignore_dead_blocks() {
    let mut input = dag(
        1,
        vec![
            // 0: Init(0) -> branch to early empty return (1) or conditional return (2/3 -> 4)
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            // 1: move then return (empty)
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: S,
                }],
                edge: Edge::Return,
                span: S,
            },
            // 2: branch to move (3) or keep (4)
            Block {
                statements: vec![],
                edge: Edge::Branch(3, 4),
                span: S,
            },
            // 3: move then goto 4
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: S,
                }],
                edge: Edge::Goto(4),
                span: S,
            },
            // 4: conditional return (IfOwned)
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
            // 5: 不可达返回块，不应出现在结果映射中
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Return,
                span: S,
            },
        ],
    );
    input.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Shared,
    }]);

    let checked = check(input);
    let conditional = conditional_returns(&checked).expect("conditional should succeed");
    assert_eq!(conditional.len(), 2);
    assert_eq!(conditional.get(&1), Some(&vec![]));
    assert_eq!(
        conditional.get(&4),
        Some(&vec![GuardedAction::IfOwned(Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        })])
    );
    assert!(!conditional.contains_key(&5));
    assert_eq!(
        uniform_returns(&checked),
        Err(Failure::Unsupported("return cleanup depends on the path"))
    );
}
