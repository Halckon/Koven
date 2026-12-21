//! `cleanup::return_resources` 来源并集、`always_owned` 判定与摘要一致性契约验证（SPEC-1131）。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::cleanup::{
    GuardedAction, OwnerResources, ResourceId, conditional_returns, plan, return_resources,
    uniform_returns,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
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

/// 从完整路径计划独立投影每个返回块的 `OwnerResources`（按 owner 逆声明序）。
fn project_from_plan(
    full: &BTreeMap<Vec<usize>, Vec<lang_frontend_kernel::cleanup::Action>>,
) -> BTreeMap<usize, Vec<OwnerResources>> {
    type SlotAccum = (usize, BTreeSet<ResourceId>);
    type ExitAccum = (usize, BTreeMap<usize, SlotAccum>);
    let mut by_exit: BTreeMap<usize, ExitAccum> = BTreeMap::new();
    for (path, actions) in full {
        let exit = *path.last().expect("non-empty path");
        let entry = by_exit.entry(exit).or_insert_with(|| (0, BTreeMap::new()));
        entry.0 += 1;
        for action in actions {
            let slot = entry
                .1
                .entry(action.owner)
                .or_insert_with(|| (0, BTreeSet::new()));
            slot.0 += 1;
            slot.1.insert(action.resource);
        }
    }
    by_exit
        .into_iter()
        .map(|(exit, (total_paths, slots))| {
            let list = slots
                .into_iter()
                .rev()
                .map(|(owner, (present_paths, origins))| OwnerResources {
                    owner,
                    always_owned: present_paths == total_paths,
                    origins,
                })
                .collect();
            (exit, list)
        })
        .collect()
}

fn assert_invariants(input: Input) {
    let checked = check(input);
    let origins = return_resources(&checked).expect("return_resources should succeed");
    let full = plan(&checked).expect("plan should succeed");
    assert_eq!(origins, project_from_plan(&full));

    if let Ok(uniform) = uniform_returns(&checked) {
        assert_eq!(uniform.len(), origins.len());
        for (exit, u_actions) in uniform {
            let o_actions = &origins[&exit];
            assert_eq!(u_actions.len(), o_actions.len());
            for (u, o) in u_actions.iter().zip(o_actions) {
                assert_eq!(u.owner, o.owner);
                assert!(o.always_owned);
                assert_eq!(o.origins, BTreeSet::from([u.resource]));
            }
        }
    }

    if let Ok(conditional) = conditional_returns(&checked) {
        assert_eq!(conditional.len(), origins.len());
        for (exit, c_actions) in conditional {
            let o_actions = &origins[&exit];
            assert_eq!(c_actions.len(), o_actions.len());
            for (c, o) in c_actions.iter().zip(o_actions) {
                match *c {
                    GuardedAction::Always(a) => {
                        assert_eq!(a.owner, o.owner);
                        assert!(o.always_owned);
                        assert_eq!(o.origins, BTreeSet::from([a.resource]));
                    }
                    GuardedAction::IfOwned(a) => {
                        assert_eq!(a.owner, o.owner);
                        assert!(!o.always_owned);
                        assert_eq!(o.origins, BTreeSet::from([a.resource]));
                    }
                }
            }
        }
    }
}

#[test]
fn origins_merge_one_many_disjoint_and_empty_arms() {
    // 4 路汇合：
    // 0 -> (1 | 2)
    // 1 -> (3 | 4)
    // 2 -> (5 | 6)
    // 3: Init(0) (origin A), 4: Init(0) (origin B) -> Many{A, B}
    // 5: Init(0) (origin C), 6: empty -> Maybe{C}
    // 3,4,5,6 -> 7(Return) -> Many{A, B, C}, always_owned = false
    let input = dag(
        1,
        vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(3, 4),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(5, 6),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Goto(7),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Goto(7),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Goto(7),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(7),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    let checked = check(input.clone());
    let res = return_resources(&checked).expect("return_resources should succeed");
    assert_eq!(
        res,
        BTreeMap::from([(
            7,
            vec![OwnerResources {
                owner: 0,
                always_owned: false,
                origins: BTreeSet::from([
                    ResourceId {
                        block: 3,
                        init_index: 0
                    },
                    ResourceId {
                        block: 4,
                        init_index: 0
                    },
                    ResourceId {
                        block: 5,
                        init_index: 0
                    },
                ]),
            }],
        )])
    );
    assert_invariants(input);
}

#[test]
fn origins_preserve_subset_sharing_and_distinct_owner_flags() {
    // owner 0 在两条路径上分别 Init 后转移给 owner 1（always_owned = true, 2 origins）；
    // owner 2 仅在一臂 Init（always_owned = false, 1 origin）。
    let input = dag(
        3,
        vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Transfer { from: 0, to: 1 },
                        span: S,
                    },
                    Statement {
                        op: Op::Init(2),
                        span: S,
                    },
                ],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Transfer { from: 0, to: 1 },
                        span: S,
                    },
                ],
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

    let checked = check(input.clone());
    let res = return_resources(&checked).expect("return_resources should succeed");
    assert_eq!(
        res,
        BTreeMap::from([(
            3,
            vec![
                OwnerResources {
                    owner: 2,
                    always_owned: false,
                    origins: BTreeSet::from([ResourceId {
                        block: 1,
                        init_index: 2
                    }]),
                },
                OwnerResources {
                    owner: 1,
                    always_owned: true,
                    origins: BTreeSet::from([
                        ResourceId {
                            block: 1,
                            init_index: 0
                        },
                        ResourceId {
                            block: 2,
                            init_index: 0
                        },
                    ]),
                },
            ],
        )])
    );
    assert_invariants(input);
}

#[test]
fn origins_match_uniform_conditional_and_plan_across_replace_fresh() {
    // 0: Init(0), Init(1) -> branch 1 (ReplaceFresh(0)) | 2 (noop) -> 3 (Return)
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
                    op: Op::ReplaceFresh(0),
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
    assert_invariants(input);
}
