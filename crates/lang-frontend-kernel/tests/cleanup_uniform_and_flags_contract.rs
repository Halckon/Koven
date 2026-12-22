//! 跨模块 cleanup::uniform 与 cleanup::flags 集成契约测试。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, FlagWrite, GuardedAction, ResourceId, conditional_returns, dag_flags, flow_flags,
    return_flags, uniform_returns,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn owned_mut(ty: usize, scoped: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable: true,
    }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn uniform_vs_conditional_vs_return_flags_on_diamond_variants() {
    // 1. 同源保留：Entry 初始化 0，两臂都不动 0 => uniform / conditional(Always) / return_flags(always_owned=true, flags={})
    let same_origin = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Shared,
        }]],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Branch(1, 2),
                span: span(0, 5),
            },
            Block {
                statements: vec![Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 10, 14)],
                    },
                    span: span(10, 15),
                }],
                edge: Edge::Goto(3),
                span: span(10, 16),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: span(20, 21),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };
    let checked_same = analyze(validate(same_origin.clone()).unwrap()).unwrap();
    let r0 = ResourceId {
        block: 0,
        init_index: 0,
    };
    assert_eq!(
        uniform_returns(&checked_same).unwrap()[&3],
        vec![Action {
            owner: 0,
            resource: r0
        }]
    );
    assert_eq!(
        conditional_returns(&checked_same).unwrap()[&3],
        vec![GuardedAction::Always(Action {
            owner: 0,
            resource: r0
        })]
    );
    let rf_same = return_flags(&checked_same).unwrap();
    assert!(rf_same.flags.is_empty());
    assert!(rf_same.writes.is_empty());
    assert!(rf_same.returns[&3][0].always_owned);

    // 2. 单臂移出：uniform 拒绝，conditional 给出 IfOwned，return_flags 生成 flags={0} 与精确写入。
    let one_arm_move = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Branch(1, 2),
                span: span(0, 5),
            },
            Block {
                statements: vec![Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 10, 14)],
                    },
                    span: span(10, 15),
                }],
                edge: Edge::Goto(3),
                span: span(10, 16),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: span(20, 21),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };
    let checked_one = analyze(validate(one_arm_move).unwrap()).unwrap();
    assert!(matches!(
        uniform_returns(&checked_one),
        Err(Failure::Unsupported(_))
    ));
    assert_eq!(
        conditional_returns(&checked_one).unwrap()[&3],
        vec![GuardedAction::IfOwned(Action {
            owner: 0,
            resource: r0
        })]
    );
    let rf_one = return_flags(&checked_one).unwrap();
    assert_eq!(rf_one.flags, BTreeSet::from([0]));
    assert!(!rf_one.returns[&3][0].always_owned);
    assert_eq!(
        rf_one.writes,
        BTreeMap::from([
            (
                0,
                vec![FlagWrite {
                    statement: 0,
                    owner: 0,
                    owned: true,
                }]
            ),
            (
                1,
                vec![FlagWrite {
                    statement: 0,
                    owner: 0,
                    owned: false,
                }]
            ),
        ])
    );

    // 3. 异源覆盖：uniform 与 conditional 都拒绝，return_flags 聚合两个来源。
    let two_origins = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Branch(1, 2),
                span: span(0, 5),
            },
            Block {
                statements: vec![Statement {
                    op: Op::ReplaceFresh(0),
                    span: span(10, 14),
                }],
                edge: Edge::Goto(3),
                span: span(10, 15),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: span(20, 21),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };
    let checked_two = analyze(validate(two_origins).unwrap()).unwrap();
    assert!(matches!(
        uniform_returns(&checked_two),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        conditional_returns(&checked_two),
        Err(Failure::Unsupported(_))
    ));
    let rf_two = return_flags(&checked_two).unwrap();
    assert!(rf_two.flags.is_empty());
    assert!(rf_two.returns[&3][0].always_owned);
    assert_eq!(
        rf_two.returns[&3][0].origins,
        BTreeSet::from([
            r0,
            ResourceId {
                block: 1,
                init_index: 0,
            }
        ])
    );
}

#[test]
fn dag_and_flow_flags_split_immediate_releases_and_track_transfer_and_self_replace() {
    // 槽 0: LexicalResource (scoped=true)
    // 槽 1: PureMoveOnly (scoped=false)
    // 槽 2: PureMoveOnly (scoped=false)
    // Entry(0):
    //   0: StorageLive(0)
    //   1: Init(0)
    //   2: Init(1)
    //   3: ReplaceFrom { source: 1, to: 1 }  // 同槽自赋值不应产生 flag write 或 overwrite
    //   -> Branch(1, 2)
    // Arm 1:
    //   0: Transfer { from: 1, to: 2 }       // from=false, to=true
    //   1: StorageDead(0)                    // 离域清理
    //   -> Goto(3)
    // Arm 2:
    //   -> Goto(3)
    // Exit(3): Return
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        locals: vec![owned_mut(0, true), owned_mut(1, false), owned_mut(1, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::StorageLive(0),
                        span: span(1, 2),
                    },
                    Statement {
                        op: Op::Init(0),
                        span: span(3, 4),
                    },
                    Statement {
                        op: Op::Init(1),
                        span: span(5, 6),
                    },
                    Statement {
                        op: Op::ReplaceFrom {
                            source: arg(1, 7, 9),
                            to: 1,
                        },
                        span: span(7, 10),
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: span(0, 12),
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::Transfer { from: 1, to: 2 },
                        span: span(20, 24),
                    },
                    Statement {
                        op: Op::StorageDead(0),
                        span: span(25, 28),
                    },
                ],
                edge: Edge::Goto(3),
                span: span(20, 30),
            },
            Block {
                statements: vec![Statement {
                    op: Op::StorageDead(0),
                    span: span(40, 41),
                }],
                edge: Edge::Goto(3),
                span: span(40, 42),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(50, 51),
            },
        ],
    };

    let dag = dag_flags(&input).unwrap();
    let flow = flow_flags(&input).unwrap();
    assert_eq!(dag, flow);

    // 词法槽 0 在两条臂都已确定持有并 StorageDead，无需条件标志；PureMoveOnly 槽 1/2 全部进入 immediate。
    assert_eq!(dag.flags, BTreeSet::from([1, 2]));
    assert!(dag.storage_ends.contains_key(&(1, 1)));
    assert!(dag.storage_ends.contains_key(&(2, 0)));
    assert!(dag.immediate.storage_ends.is_empty());

    assert!(dag.returns.get(&3).is_none_or(Vec::is_empty));
    assert_eq!(
        dag.immediate.returns[&3]
            .iter()
            .map(|s| s.owner)
            .collect::<Vec<_>>(),
        vec![2, 1]
    );

    // 同槽 ReplaceFrom(1 -> 1) 在块 0 的语句 3 不应产生任何标志写入。
    let block0_writes = &dag.writes[&0];
    assert!(block0_writes.iter().all(|w| w.statement != 3));
    assert_eq!(
        block0_writes,
        &vec![FlagWrite {
            statement: 2,
            owner: 1,
            owned: true,
        }]
    );

    // Arm 1 的 Transfer(1 -> 2) 必须先写 1=false 再写 2=true，随后 StorageDead(0) 写 0=false。
    assert_eq!(
        dag.writes[&1],
        vec![
            FlagWrite {
                statement: 0,
                owner: 1,
                owned: false,
            },
            FlagWrite {
                statement: 0,
                owner: 2,
                owned: true,
            },
        ]
    );
}
