//! P0 K02 准入子集（直线型局部与整值移动）与 fail-closed `Invalid` / `Unsupported` 契约测试。
//!
//! 只读内核契约验证：不启用 Phase 3 生产切流，仅锁定 K02 候选白名单在
//! `check_flow`、`check_flow_in_loop_order` 与 `graph::validate` + `ownership::analyze`
//! 之间的一致性及异常输入 fail-closed 行为。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow, check_flow_in_loop_order_with_round};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn whole(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        receiver: false,
        name: None,
        element: None,
    }
}

fn owned_local(ty: usize, scoped: bool, mutable: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn k02_straight_line_whole_value_move_and_reinit_agree_across_entrypoints() {
    // 用例 1：LexicalResource 的 Init -> Move -> Move，三入口必须一致报 MOVE_UNAVAILABLE 且主区间相同。
    let double_move = |ty_class: TypeClass| Input {
        source_len: 64,
        types: vec![ty_class],
        callees: vec![],
        locals: vec![owned_local(0, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(8, 12),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(16, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };

    let expected = Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span: sp(16, 20),
        conflict: None,
    });
    assert_eq!(
        check_flow(double_move(TypeClass::LexicalResource)),
        expected
    );
    assert_eq!(
        check_flow_in_loop_order_with_round(&double_move(TypeClass::LexicalResource), &[], &[]),
        (expected.clone(), true)
    );
    let validated = graph::validate(double_move(TypeClass::LexicalResource))
        .expect("LexicalResource straight-line move graph is valid");
    assert_eq!(analyze(validated).map(|_| ()), expected);

    // PureMoveOnly 在 check_flow 与 loop_order 入口一致，而在仅支持 LexicalResource 的 graph::validate 上 fail-closed。
    assert_eq!(check_flow(double_move(TypeClass::PureMoveOnly)), expected);
    assert_eq!(
        check_flow_in_loop_order_with_round(&double_move(TypeClass::PureMoveOnly), &[], &[]),
        (expected, true)
    );
    assert!(matches!(
        graph::validate(double_move(TypeClass::PureMoveOnly)),
        Err(Failure::Unsupported(_))
    ));

    // 用例 2：LexicalResource 的 Init -> Move -> ReplaceFresh -> Move，三入口必须一致接受。
    let reinit_move = || Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, false, true)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(8, 12),
                },
                Statement {
                    op: Op::ReplaceFresh(0),
                    span: sp(14, 18),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(22, 26),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };

    assert_eq!(check_flow(reinit_move()), Ok(()));
    assert_eq!(
        check_flow_in_loop_order_with_round(&reinit_move(), &[], &[]),
        (Ok(()), false)
    );
    let validated = graph::validate(reinit_move()).expect("straight-line reinit graph is valid");
    assert!(analyze(validated).is_ok());
}

#[test]
fn k02_straight_line_call_arguments_enforce_move_and_loan_exclusivity() {
    // Own + Own 在同一 PureMoveOnly 槽上：第二实参报 MOVE_UNAVAILABLE。
    let dup_own = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
        ]],
        locals: vec![owned_local(0, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![whole(0, sp(8, 10)), whole(0, sp(12, 14))],
                        reserved_receiver: false,
                    },
                    span: sp(6, 16),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };
    assert_eq!(
        check_flow(dup_own),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: sp(12, 14),
            conflict: None,
        })
    );

    // Borrow + Inout 在同一可变槽上：报 LOAN_CONFLICT 且冲突来源为前序实参。
    let borrow_inout = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
        ]],
        locals: vec![owned_local(0, false, true)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![whole(0, sp(8, 10)), whole(0, sp(12, 14))],
                        reserved_receiver: false,
                    },
                    span: sp(6, 16),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };
    assert_eq!(
        check_flow(borrow_inout),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: sp(12, 14),
            conflict: Some(sp(8, 10)),
        })
    );

    // Copyable 槽支持同调用两次 Own 传参（按值复制不清空原槽）。
    let copyable_dup_own = Input {
        source_len: 64,
        types: vec![TypeClass::Copyable],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
        ]],
        locals: vec![owned_local(0, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![whole(0, sp(8, 10)), whole(0, sp(12, 14))],
                        reserved_receiver: false,
                    },
                    span: sp(6, 16),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };
    assert_eq!(check_flow(copyable_dup_own), Ok(()));
}

#[test]
fn k02_malformed_inputs_always_fail_closed_as_invalid() {
    let cases: Vec<(&str, Input)> = vec![
        (
            "empty_blocks",
            Input {
                source_len: 16,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![],
            },
        ),
        (
            "entry_out_of_bounds",
            Input {
                source_len: 16,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 1,
                blocks: vec![Block {
                    statements: vec![],
                    edge: Edge::Return,
                    span: sp(0, 8),
                }],
            },
        ),
        (
            "local_index_out_of_bounds",
            Input {
                source_len: 16,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![Statement {
                        op: Op::Init(1),
                        span: sp(0, 4),
                    }],
                    edge: Edge::Return,
                    span: sp(0, 8),
                }],
            },
        ),
        (
            "span_exceeds_source_len",
            Input {
                source_len: 10,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![Statement {
                        op: Op::Init(0),
                        span: sp(0, 12),
                    }],
                    edge: Edge::Return,
                    span: sp(0, 10),
                }],
            },
        ),
        (
            "reversed_span",
            Input {
                source_len: 16,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![Statement {
                        op: Op::Init(0),
                        span: sp(6, 2),
                    }],
                    edge: Edge::Return,
                    span: sp(0, 10),
                }],
            },
        ),
        (
            "double_init_on_live_slot",
            Input {
                source_len: 32,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![
                        Statement {
                            op: Op::Init(0),
                            span: sp(0, 4),
                        },
                        Statement {
                            op: Op::Init(0),
                            span: sp(6, 10),
                        },
                    ],
                    edge: Edge::Return,
                    span: sp(0, 16),
                }],
            },
        ),
        (
            "unclosed_scoped_storage_at_return",
            Input {
                source_len: 32,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, true, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![Statement {
                        op: Op::StorageLive(0),
                        span: sp(0, 4),
                    }],
                    edge: Edge::Return,
                    span: sp(0, 16),
                }],
            },
        ),
    ];

    for (name, input) in cases {
        let res = check_flow(input);
        assert!(
            matches!(res, Err(Failure::Invalid(_))),
            "case `{name}` must fail closed as Failure::Invalid, got {res:?}"
        );
    }
}

#[test]
fn non_k02_persistent_borrow_fails_closed_on_dag_validate_while_check_flow_accepts() {
    let persistent_borrow = || Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![owned_local(0, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: whole(0, sp(6, 10)),
                        tail: Box::new([]),
                        kind: BorrowKind::Shared,
                    },
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::BorrowUse(0),
                    span: sp(12, 16),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: sp(18, 22),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };

    // 完整流入口接受持久化借用；而仅支持无借用整值分析的 `graph::validate` 必须 fail-closed 报 Unsupported。
    assert_eq!(check_flow(persistent_borrow()), Ok(()));
    assert!(matches!(
        graph::validate(persistent_borrow()),
        Err(Failure::Unsupported(_))
    ));
}
