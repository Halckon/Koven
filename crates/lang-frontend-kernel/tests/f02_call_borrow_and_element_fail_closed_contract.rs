//! P1 / F02 `CallUnit`、`BorrowOpen`/`BorrowClose`、`ReplaceFrom` 与 `Write` 缺证据/畸形输入负向契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对不匹配 callee/实参模式、借用未关闭/重复打开/未知编号、
//! 以及 `ReplaceFrom` 跨类型或 `Write` 不可变根时一律 fail-closed，不静默推断或放行。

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
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn f02_call_unit_invalid_callee_and_reserved_receiver_mode_fail_closed() {
    // 1. 越界 callee 下标 -> Failure::Invalid。
    let bad_callee = Input {
        source_len: 48,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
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
                        arguments: vec![whole(0, sp(6, 10))],
                        reserved_receiver: false,
                    },
                    span: sp(6, 12),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 20),
        }],
    };
    assert!(matches!(check_flow(bad_callee), Err(Failure::Invalid(_))));

    // 2. reserved_receiver=true 但第一个形参为 Shared（非 Inout）-> Failure::Invalid。
    let bad_reserved = Input {
        source_len: 48,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Shared,
        }]],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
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
                        arguments: vec![whole(0, sp(6, 10))],
                        reserved_receiver: true,
                    },
                    span: sp(6, 12),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 20),
        }],
    };
    assert!(matches!(
        check_flow(bad_reserved),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn f02_borrow_lifecycle_unclosed_unknown_and_duplicate_open_fail_closed() {
    let base = |stmts: Vec<Statement>| Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        entry: 0,
        blocks: vec![Block {
            statements: stmts,
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    };

    // 1. BorrowClose 使用未打开的 borrow id -> Failure::Invalid。
    assert!(matches!(
        check_flow(base(vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::BorrowClose(7),
                span: sp(6, 10),
            },
        ])),
        Err(Failure::Invalid(_))
    ));

    // 2. BorrowOpen 未在 Return 前关闭 -> Failure::Invalid。
    assert!(matches!(
        check_flow(base(vec![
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
        ])),
        Err(Failure::Invalid(_))
    ));

    // 3. 同一 borrow id 重复 BorrowOpen -> Failure::Invalid。
    assert!(matches!(
        check_flow(base(vec![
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
                op: Op::BorrowClose(0),
                span: sp(12, 16),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole(0, sp(18, 22)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(18, 22),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(24, 28),
            },
        ])),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn f02_replace_from_type_mismatch_and_immutable_target_fail_closed() {
    // 1. ReplaceFrom 源槽与目标槽类型不同 -> Failure::Invalid。
    let type_mismatch = Input {
        source_len: 48,
        types: vec![TypeClass::PureMoveOnly, TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 1,
                scoped: false,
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
                    op: Op::Init(1),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::ReplaceFrom {
                        source: whole(1, sp(14, 18)),
                        to: 0,
                    },
                    span: sp(12, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 28),
        }],
    };
    assert!(matches!(
        check_flow(type_mismatch),
        Err(Failure::Invalid(_))
    ));

    // 2. ReplaceFrom 目标为不可变 Owned 根 -> Failure::Invalid。
    let immut_target = Input {
        source_len: 48,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: false,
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
                    op: Op::Init(1),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::ReplaceFrom {
                        source: whole(1, sp(14, 18)),
                        to: 0,
                    },
                    span: sp(12, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 28),
        }],
    };
    assert!(matches!(
        check_flow(immut_target),
        Err(Failure::Invalid(_))
    ));
}
