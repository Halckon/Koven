//! `linear_flow_diagnostics` 契约测试：验证放宽单块多错误入口同时保持旧 `linear_diagnostics` 窄切片不变。
use lang_frontend_kernel::{
    Failure,
    input::{
        Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
        Parameter, Root, Span, Statement, TypeClass,
    },
    ownership::{LinearRejection, linear_diagnostics, linear_flow_diagnostics},
};

const fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: sp(start, end),
    }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: sp(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn linear_flow_diagnostics_admits_copyable_and_borrowed_roots_while_preserving_narrow_linear() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::Copyable, TypeClass::PureMoveOnly],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 1,
                scoped: false,
                root: Root::Shared,
                mutable: false,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 2),
                stmt(Op::Move(0), 3, 5),
                stmt(Op::Move(0), 6, 8),
                stmt(Op::Init(1), 9, 11),
                stmt(Op::Move(1), 12, 14),
                stmt(Op::Move(1), 15, 17),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    // 原有 narrow linear_diagnostics 契约保持不变
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));

    // 新入口接纳 Copyable 与 Shared 根，按检查顺序返回两条 MOVE_BORROWED 且不派生 MOVE_UNAVAILABLE
    assert_eq!(
        linear_flow_diagnostics(&input).unwrap(),
        vec![
            LinearRejection {
                statement: 4,
                code: "MOVE_BORROWED",
                local: 1,
                span: sp(12, 14),
                conflict: None,
                prior_move: None,
            },
            LinearRejection {
                statement: 5,
                code: "MOVE_BORROWED",
                local: 1,
                span: sp(15, 17),
                conflict: None,
                prior_move: None,
            },
        ]
    );
}

#[test]
fn linear_flow_diagnostics_reports_writes_and_escapes_in_evaluation_order() {
    let mut write_arg = arg(0, 8, 12);
    write_arg.field = Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: sp(1, 3),
        },
        access: FieldAccess::Payload,
    });
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 2),
                stmt(Op::Move(0), 4, 6),
                stmt(Op::Write(write_arg), 8, 12),
                stmt(Op::Escape(arg(0, 14, 18)), 14, 18),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));

    assert_eq!(
        linear_flow_diagnostics(&input).unwrap(),
        vec![
            LinearRejection {
                statement: 2,
                code: "LOAN_UNAVAILABLE",
                local: 0,
                span: sp(8, 12),
                conflict: None,
                prior_move: Some(sp(4, 6)),
            },
            LinearRejection {
                statement: 3,
                code: "MOVE_UNAVAILABLE",
                local: 0,
                span: sp(14, 18),
                conflict: None,
                prior_move: Some(sp(4, 6)),
            },
        ]
    );
}

#[test]
fn linear_flow_diagnostics_suppresses_duplicate_borrow_open_after_rejected_rhs_call() {
    // 对应 `borrow val item = view(source, source)`：CallUnit 已对 source 报 LOAN_UNAVAILABLE，
    // 同语句区间内的 BorrowOpen 不再重复报第二条 LOAN_UNAVAILABLE。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
        ]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 4),
                stmt(
                    Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 20, 26), arg(0, 28, 34)],
                    },
                    15,
                    35,
                ),
                stmt(
                    Op::BorrowOpen {
                        borrow: 0,
                        source: arg(0, 28, 34),
                        tail: Box::new([]),
                        kind: BorrowKind::Shared,
                    },
                    10,
                    35,
                ),
                stmt(Op::BorrowClose(0), 36, 40),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    assert_eq!(
        linear_flow_diagnostics(&input).unwrap(),
        vec![LinearRejection {
            statement: 1,
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: sp(28, 34),
            conflict: None,
            prior_move: Some(sp(20, 26)),
        }]
    );
}

#[test]
fn linear_flow_diagnostics_still_rejects_multi_block_cfg() {
    let input = Input {
        source_len: 16,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Goto(1),
                span: sp(0, 4),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(4, 8),
            },
        ],
    };

    assert_eq!(
        linear_flow_diagnostics(&input),
        Err(Failure::Unsupported(
            "linear diagnostics require one returning block"
        ))
    );
}
