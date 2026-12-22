//! P1 / K02 多块菱形控制流、两阶段接收者预约与异常 CFG fail-closed 边界契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `check_flow`、`check_flow_in_loop_order_with_round`
//! 与 `graph::validate` + `ownership::analyze` 在菱形分支、两阶段预约与畸形 CFG 上的确定性一致。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter, Root,
    Span, Statement, TypeClass,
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

fn receiver(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        receiver: true,
        name: None,
        element: None,
    }
}

fn copyable_field_arg(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: Some(FieldPlace {
            field: Field {
                owner: 0,
                ty: 1,
                span: sp(1, 5),
            },
            access: FieldAccess::Payload,
        }),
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
fn k02_diamond_cfg_branch_move_and_reinit_parity() {
    // 菱形分支：左臂移出 local 0 未重赋，右臂保留，合流块 3 再次移出 -> 三入口一致报 MOVE_UNAVAILABLE。
    let diamond_conflict = || Input {
        source_len: 96,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, false, true)],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Branch(1, 2),
                span: sp(0, 10),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(12, 16),
                }],
                edge: Edge::Goto(3),
                span: sp(12, 20),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(22, 26),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(30, 34),
                }],
                edge: Edge::Return,
                span: sp(28, 40),
            },
        ],
    };

    let expected = Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span: sp(30, 34),
        conflict: None,
    });
    assert_eq!(check_flow(diamond_conflict()), expected);
    assert_eq!(
        check_flow_in_loop_order_with_round(&diamond_conflict(), &[], &[]),
        (expected.clone(), true)
    );
    let validated = graph::validate(diamond_conflict()).expect("diamond CFG is valid");
    assert_eq!(analyze(validated).map(|_| ()), expected);

    // 左臂移出后在合流前 ReplaceFresh(0) 重赋 -> 三入口一致接受。
    let diamond_reinit = || {
        let mut input = diamond_conflict();
        input.blocks[1].statements.push(Statement {
            op: Op::ReplaceFresh(0),
            span: sp(17, 19),
        });
        input
    };
    assert_eq!(check_flow(diamond_reinit()), Ok(()));
    assert_eq!(
        check_flow_in_loop_order_with_round(&diamond_reinit(), &[], &[]),
        (Ok(()), false)
    );
    let validated = graph::validate(diamond_reinit()).expect("diamond reinit CFG is valid");
    assert!(analyze(validated).is_ok());
}

#[test]
fn k02_two_phase_reserved_receiver_and_loop_order_parity() {
    // 用例 1：两阶段预约期间允许复制同根上的 Copyable 字段；关闭 reserved_receiver 则报冲突。
    let field_copy_call = |reserved_receiver: bool| Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
            Parameter {
                ty: 1,
                mode: Mode::Own,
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
                        arguments: vec![
                            receiver(0, sp(8, 10)),
                            copyable_field_arg(0, sp(14, 16)),
                        ],
                        reserved_receiver,
                    },
                    span: sp(6, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };
    assert_eq!(check_flow(field_copy_call(true)), Ok(()));
    assert_eq!(
        check_flow_in_loop_order_with_round(&field_copy_call(true), &[], &[]),
        (Ok(()), false)
    );
    let expected_conflict = Err(Failure::Reject {
        code: "LOAN_CONFLICT",
        local: 0,
        span: sp(14, 16),
        conflict: Some(sp(8, 10)),
    });
    assert_eq!(check_flow(field_copy_call(false)), expected_conflict);

    // 用例 2：激活时仍存活的整根 Shared / Inout / Own 实参在两阶段下同样报 LOAN_CONFLICT。
    let whole_arg_call = |second_mode: Mode| Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
            Parameter {
                ty: 0,
                mode: second_mode,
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
                        arguments: vec![receiver(0, sp(8, 10)), whole(0, sp(14, 16))],
                        reserved_receiver: true,
                    },
                    span: sp(6, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };
    for mode in [Mode::Shared, Mode::Inout, Mode::Own] {
        assert_eq!(
            check_flow(whole_arg_call(mode)),
            expected_conflict,
            "{mode:?}"
        );
        assert_eq!(
            check_flow_in_loop_order_with_round(&whole_arg_call(mode), &[], &[]),
            (expected_conflict.clone(), true),
            "{mode:?}"
        );
    }
}

#[test]
fn k02_malformed_cfg_edges_and_callee_arity_fail_closed_as_invalid() {
    let cases: Vec<(&str, Input)> = vec![
        (
            "goto_target_out_of_bounds",
            Input {
                source_len: 32,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![],
                    edge: Edge::Goto(2),
                    span: sp(0, 8),
                }],
            },
        ),
        (
            "branch_target_out_of_bounds",
            Input {
                source_len: 32,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![],
                locals: vec![owned_local(0, false, false)],
                entry: 0,
                blocks: vec![Block {
                    statements: vec![],
                    edge: Edge::Branch(0, 5),
                    span: sp(0, 8),
                }],
            },
        ),
        (
            "callee_index_out_of_bounds",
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
                            op: Op::CallUnit {
                                callee: 1,
                                arguments: vec![whole(0, sp(6, 8))],
                                reserved_receiver: false,
                            },
                            span: sp(5, 10),
                        },
                    ],
                    edge: Edge::Return,
                    span: sp(0, 16),
                }],
            },
        ),
        (
            "callee_arity_mismatch",
            Input {
                source_len: 32,
                types: vec![TypeClass::PureMoveOnly],
                callees: vec![vec![Parameter {
                    ty: 0,
                    mode: Mode::Own,
                }]],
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
                                arguments: vec![whole(0, sp(6, 8)), whole(0, sp(10, 12))],
                                reserved_receiver: false,
                            },
                            span: sp(5, 14),
                        },
                    ],
                    edge: Edge::Return,
                    span: sp(0, 20),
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
