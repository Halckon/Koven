//! `Copyable`、`PureMoveOnly` 与 `BindOwn` 在 `ownership::check_flow` 中的交互契约（SPEC-1139）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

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

#[test]
fn copyable_whole_value_write_and_copy_respect_exclusive_borrow() {
    let base = |exclusive_op: Option<Op>| Input {
        source_len: 80,
        types: vec![TypeClass::Copyable],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        entry: 0,
        blocks: vec![Block {
            statements: if let Some(op) = exclusive_op {
                vec![
                    Statement {
                        op: Op::Init(0),
                        span: sp(0, 4),
                    },
                    Statement {
                        op: Op::BorrowOpen {
                            borrow: 0,
                            source: whole(0, sp(6, 9)),
                            tail: Box::new([]),
                            kind: BorrowKind::Exclusive,
                        },
                        span: sp(6, 9),
                    },
                    Statement {
                        op,
                        span: sp(12, 16),
                    },
                    Statement {
                        op: Op::BorrowClose(0),
                        span: sp(20, 24),
                    },
                ]
            } else {
                vec![
                    Statement {
                        op: Op::Init(0),
                        span: sp(0, 4),
                    },
                    Statement {
                        op: Op::CallUnit {
                            callee: 0,
                            arguments: vec![whole(0, sp(6, 9))],
                            reserved_receiver: false,
                        },
                        span: sp(6, 9),
                    },
                    // Copyable 交付后仍可用，支持再次整值 Write 与再次 CallUnit(Own)。
                    Statement {
                        op: Op::Write(whole(0, sp(12, 16))),
                        span: sp(12, 16),
                    },
                    Statement {
                        op: Op::CallUnit {
                            callee: 0,
                            arguments: vec![whole(0, sp(20, 24))],
                            reserved_receiver: false,
                        },
                        span: sp(20, 24),
                    },
                ]
            },
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    };

    assert_eq!(check_flow(base(None)), Ok(()));
    for op in [
        Op::Write(whole(0, sp(12, 16))),
        Op::CallUnit {
            callee: 0,
            arguments: vec![whole(0, sp(12, 16))],
            reserved_receiver: false,
        },
    ] {
        assert_eq!(
            check_flow(base(Some(op))),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: sp(12, 16),
                conflict: Some(sp(6, 9)),
            })
        );
    }
}

#[test]
fn bind_own_consumes_source_and_requires_closed_storage_before_rebind() {
    let input = Input {
        source_len: 80,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: true,
                root: Root::Owned,
                mutable: false,
            },
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::StorageLive(1),
                    span: sp(6, 9),
                },
                Statement {
                    op: Op::BindOwn { from: 0, to: 1 },
                    span: sp(10, 14),
                },
                Statement {
                    op: Op::StorageDead(1),
                    span: sp(16, 19),
                },
                // 源槽 0 已被 BindOwn 移走，再次 Move 应拒绝。
                Statement {
                    op: Op::Move(0),
                    span: sp(22, 26),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    };

    assert!(matches!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            ..
        })
    ));
}
