//! 跨模块 borrows、cleanup::origins 与 cleanup::trace 集成契约测试。

use std::collections::BTreeSet;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{Disposition, Instance, Replay, all_returns};
use lang_frontend_kernel::cleanup::{ResourceId, dag_flags, flow_flags, return_resources};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow};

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

fn field_arg(local: usize, start: usize, end: usize, field_span: Span) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: Some(FieldPlace {
            field: Field {
                owner: 0,
                span: field_span,
                ty: 0,
            },
            access: FieldAccess::Inline,
        }),
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn borrows_field_prefix_separation_and_root_conflict_across_statements() {
    let f1 = span(1, 2);
    let f2 = span(3, 4);
    let tail_a = FieldPlace {
        field: Field {
            owner: 0,
            span: span(5, 6),
            ty: 0,
        },
        access: FieldAccess::Inline,
    };
    let tail_b = FieldPlace {
        field: Field {
            owner: 0,
            span: span(7, 8),
            ty: 0,
        },
        access: FieldAccess::Inline,
    };

    // 共享借用 a.f1.tail_a 期间，允许写入分离的 a.f1.tail_b 与 a.f2，
    // 但写入 a.f1（前缀）或 Move(a)（整根）必须报 LOAN_CONFLICT。
    let disjoint_writes = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: field_arg(0, 10, 14, f1),
                        tail: Box::new([tail_a]),
                        kind: BorrowKind::Shared,
                    },
                    span: span(10, 15),
                },
                Statement {
                    op: Op::Write(field_arg(0, 20, 24, f2)),
                    span: span(20, 25),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: span(30, 32),
                },
                Statement {
                    op: Op::Move(0),
                    span: span(40, 42),
                },
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    assert_eq!(check_flow(disjoint_writes), Ok(()));

    // 在持有 a.f1.tail_a 期间直接对 a.f1（更短前缀）执行 MoveComponent，必须冲突。
    let prefix_conflict = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: field_arg(0, 10, 14, f1),
                        tail: Box::new([tail_a]),
                        kind: BorrowKind::Shared,
                    },
                    span: span(10, 15),
                },
                Statement {
                    op: Op::MoveComponent {
                        place: field_arg(0, 20, 24, f1),
                        tail: Box::new([]),
                        element: false,
                    },
                    span: span(20, 25),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: span(30, 32),
                },
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    assert_eq!(
        check_flow(prefix_conflict),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(20, 24),
            conflict: Some(span(10, 15)),
        })
    );

    // tail 不同的兄弟字段借用期间允许写入 tail_b。
    let sibling_write = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: field_arg(0, 10, 14, f1),
                        tail: Box::new([tail_a]),
                        kind: BorrowKind::Shared,
                    },
                    span: span(10, 15),
                },
                Statement {
                    op: Op::MoveComponent {
                        place: field_arg(0, 20, 24, f1),
                        tail: Box::new([tail_b]),
                        element: false,
                    },
                    span: span(20, 25),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: span(30, 32),
                },
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    // tail_b 与 tail_a 分离，因此不会报 LOAN_CONFLICT，只报分量移出 MOVE_COMPONENT。
    assert_eq!(
        check_flow(sibling_write),
        Err(Failure::Reject {
            code: "MOVE_COMPONENT",
            local: 0,
            span: span(20, 24),
            conflict: None,
        })
    );
}

#[test]
fn cleanup_trace_replay_long_loop_matches_counts_and_rejects_tampered_occurrence() {
    // 入口(0) -> 循环头(1) -> 循环体(2): ReplaceFresh(0) -> 回边(1) / 退出(3): Return
    // 重放超过 8 步，覆盖 Replay::visit_path 的计数表路径（!scan 分支）。
    let input = Input {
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
                edge: Edge::Goto(1),
                span: span(0, 5),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: span(10, 11),
            },
            Block {
                statements: vec![Statement {
                    op: Op::ReplaceFresh(0),
                    span: span(20, 25),
                }],
                edge: Edge::Goto(1),
                span: span(20, 26),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };

    // 5 次循环体，总路径长度 13 > 8，块数 4，13*13 > 4/16 => 必走 visits 计数表路径。
    let path = vec![0, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 3];
    let replay = Replay::new(&input).unwrap();
    let events = replay.replay(&path).unwrap();

    // 5 次 Overwrite + 1 次 Return = 6 个事件。
    assert_eq!(events.len(), 6);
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
    assert_eq!(events[0].disposition, Disposition::Overwrite);
    for (occ, event) in events.iter().enumerate().take(5).skip(1) {
        assert_eq!(event.disposition, Disposition::Overwrite);
        assert_eq!(
            event.instance.site,
            ResourceId {
                block: 2,
                init_index: 0,
            }
        );
        assert_eq!(event.instance.occurrence, occ);
    }
    assert_eq!(events[5].disposition, Disposition::Return);
    assert_eq!(
        events[5].instance.site,
        ResourceId {
            block: 2,
            init_index: 0,
        }
    );
    assert_eq!(events[5].instance.occurrence, 5);

    // 未篡改轨迹必须通过 verify。
    assert_eq!(replay.verify(&path, &events), Ok(()));

    // 篡改最后一次 occurrence 必须失败。
    let mut tampered = events;
    tampered[5].instance.occurrence = 4;
    assert!(matches!(
        replay.verify(&path, &tampered),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn all_returns_agrees_with_return_resources_and_flags_on_diamond_with_overwrite() {
    // 0: Init(0) -> Branch(1, 2)
    // 1: ReplaceFresh(0) -> Goto(3)
    // 2: CallUnit(own, 0) -> Goto(3)
    // 3: Return
    let input = Input {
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
                    op: Op::ReplaceFresh(0),
                    span: span(10, 14),
                }],
                edge: Edge::Goto(3),
                span: span(10, 15),
            },
            Block {
                statements: vec![Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![Argument {
                            local: 0,
                            span: span(20, 24),
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        }],
                    },
                    span: span(20, 25),
                }],
                edge: Edge::Goto(3),
                span: span(20, 26),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(30, 31),
            },
        ],
    };

    let checked = analyze(validate(input.clone()).unwrap()).unwrap();
    let resources = return_resources(&checked).unwrap();
    let traces = all_returns(&input).unwrap();
    assert_eq!(traces.len(), 2);

    // 收集所有返回路径上仍在 Return 处持有的来源集合。
    let mut returned_origins = BTreeSet::new();
    let mut returned_on_all = true;
    for events in traces.values() {
        let ret: Vec<_> = events
            .iter()
            .filter(|e| e.disposition == Disposition::Return && e.owner == 0)
            .collect();
        if ret.is_empty() {
            returned_on_all = false;
        }
        for e in ret {
            returned_origins.insert(e.instance.site);
        }
    }

    let exit_slots = &resources[&3];
    assert_eq!(exit_slots.len(), 1);
    assert_eq!(exit_slots[0].owner, 0);
    assert_eq!(exit_slots[0].always_owned, returned_on_all);
    assert!(!returned_on_all);
    assert_eq!(exit_slots[0].origins, returned_origins);

    // dag_flags 与 flow_flags 在无环钻石图上完全一致。
    assert_eq!(dag_flags(&input), flow_flags(&input));
}
