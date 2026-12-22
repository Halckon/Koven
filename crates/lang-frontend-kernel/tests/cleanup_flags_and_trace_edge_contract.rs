//! cleanup::flags 与 cleanup::trace 在 CallSharedFieldOwn、MoveCapture、异根 ReplaceFrom 与回边下的契约测试。

use std::collections::BTreeSet;

use lang_frontend_kernel::cleanup::trace::{Disposition, Instance, replay};
use lang_frontend_kernel::cleanup::{FlagWrite, ResourceId, dag_flags, flow_flags};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};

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
fn flags_track_distinct_root_replace_from_and_overwrite_in_order() {
    // Entry(0):
    //   0: Init(0)
    //   1: Init(1)
    //   -> Branch(1, 2)
    // Arm 1:
    //   0: ReplaceFrom { source: 1, to: 0 }  // 覆盖旧 0，移空 1，写入 1=false, 0=true
    //   -> Goto(3)
    // Arm 2:
    //   0: Move(1)                           // 仅移空 1
    //   -> Goto(3)
    // Exit(3): Return
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false), owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: span(1, 2),
                    },
                    Statement {
                        op: Op::Init(1),
                        span: span(3, 4),
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: span(0, 6),
            },
            Block {
                statements: vec![Statement {
                    op: Op::ReplaceFrom {
                        source: arg(1, 10, 12),
                        to: 0,
                    },
                    span: span(10, 14),
                }],
                edge: Edge::Goto(3),
                span: span(10, 15),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(1),
                    span: span(20, 22),
                }],
                edge: Edge::Goto(3),
                span: span(20, 24),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };

    let dag = dag_flags(&input).unwrap();
    let flow = flow_flags(&input).unwrap();
    assert_eq!(dag, flow);

    // 槽 0 在所有路径上始终持有（Arm 1 覆盖后仍持有，Arm 2 保持原实例），不需要 flag；
    // 槽 1 在 Arm 1 已被 ReplaceFrom 移空，在 Arm 2 已被 Move 移空，因此退出处为空也不需要 flag。
    assert!(dag.flags.is_empty());
    assert!(dag.writes.is_empty());
    assert!(dag.overwrites.contains_key(&(1, 0)));
    assert_eq!(
        dag.overwrites[&(1, 0)].origins,
        BTreeSet::from([ResourceId {
            block: 0,
            init_index: 0,
        }])
    );
    assert_eq!(dag.returns[&3].len(), 1);
    assert_eq!(dag.returns[&3][0].owner, 0);
    assert!(dag.returns[&3][0].always_owned);
    assert_eq!(
        dag.returns[&3][0].origins,
        BTreeSet::from([
            ResourceId {
                block: 0,
                init_index: 0,
            },
            ResourceId {
                block: 0,
                init_index: 1,
            },
        ])
    );

    // 重放 Arm 1 路径：ReplaceFrom 发出 Overwrite(0)，最后 Return(0 holding Init(1))。
    let events = replay(&input, &[0, 1, 3]).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].owner, 0);
    assert_eq!(events[0].disposition, Disposition::Overwrite);
    assert_eq!(
        events[0].instance,
        Instance {
            site: ResourceId {
                block: 0,
                init_index: 0,
            },
            occurrence: 1,
        }
    );
    assert_eq!(events[1].owner, 0);
    assert_eq!(events[1].disposition, Disposition::Return);
    assert_eq!(
        events[1].instance,
        Instance {
            site: ResourceId {
                block: 0,
                init_index: 1,
            },
            occurrence: 1,
        }
    );
}

#[test]
fn flags_track_call_shared_field_own_and_move_capture_with_branch_condition() {
    // 槽 0: LexicalResource, 槽 1: PureMoveOnly
    // callee 0: (shared, own)
    let field = Field {
        owner: 0,
        span: span(2, 3),
        ty: 2,
    };
    let input = Input {
        source_len: 100,
        types: vec![
            TypeClass::LexicalResource,
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
        ],
        locals: vec![owned_mut(0, false), owned_mut(1, false)],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 1,
                mode: Mode::Own,
            },
        ]],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: span(1, 2),
                    },
                    Statement {
                        op: Op::Init(1),
                        span: span(4, 5),
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: span(0, 6),
            },
            Block {
                statements: vec![Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 10, 12), arg(1, 14, 16)],
                    },
                    span: span(10, 20),
                }],
                edge: Edge::Goto(3),
                span: span(10, 21),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: span(25, 28),
                }],
                edge: Edge::Goto(3),
                span: span(25, 29),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };

    let dag = dag_flags(&input).unwrap();
    let flow = flow_flags(&input).unwrap();
    assert_eq!(dag, flow);

    // CallSharedFieldOwn 在无 MoveCapture 时同样被 dag_flags 与 flow_flags 接受且结果一致。
    let mut shared_field_input = input;
    shared_field_input.callees[0][0].ty = 2;
    shared_field_input.blocks[1].statements[0].op = Op::CallSharedFieldOwn {
        callee: 0,
        field,
        arguments: [arg(0, 10, 12), arg(1, 14, 16)],
    };
    assert_eq!(dag_flags(&shared_field_input).unwrap(), dag);
    assert_eq!(flow_flags(&shared_field_input).unwrap(), flow);

    // 槽 0 在 Arm 2 被 MoveCapture；槽 1 在 Arm 1 被 CallSharedFieldOwn 的 Own 参数消费。
    assert_eq!(flow.flags, BTreeSet::from([0, 1]));
    assert_eq!(
        flow.writes[&1],
        vec![FlagWrite {
            statement: 0,
            owner: 1,
            owned: false,
        }]
    );
    assert_eq!(
        flow.writes[&2],
        vec![FlagWrite {
            statement: 0,
            owner: 0,
            owned: false,
        }]
    );
    assert_eq!(flow.returns[&3].len(), 1);
    assert_eq!(flow.returns[&3][0].owner, 0);
    assert!(!flow.returns[&3][0].always_owned);
    assert_eq!(flow.immediate.returns[&3].len(), 1);
    assert_eq!(flow.immediate.returns[&3][0].owner, 1);
    assert!(!flow.immediate.returns[&3][0].always_owned);
}
