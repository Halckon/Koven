//! SPEC-1142：`BorrowKind`（`Shared`/`Exclusive`/`Reserved`/`IterationSource`）与 `receiver` 两阶段借用契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter,
    Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;
use lang_frontend_kernel::receiver::{self, Effect, SharedEnd};

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn whole_arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn field_arg(local: usize, start: usize, end: usize, field_decl: Span) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: Some(FieldPlace {
            field: lang_frontend_kernel::input::Field {
                owner: 0,
                ty: 0,
                span: field_decl,
            },
            access: FieldAccess::Inline,
        }),
        element: None,
        receiver: false,
        name: None,
    }
}

fn linear_input(root: Root, mutable: bool, statements: Vec<Statement>) -> Input {
    Input {
        source_len: 200,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root,
            mutable,
        }],
        callees: vec![
            vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }],
            vec![Parameter {
                ty: 0,
                mode: Mode::Own,
            }],
        ],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 199),
        }],
    }
}

#[test]
fn borrow_kind_structural_guards_reject_invalid_exclusive_and_reserved_opens() {
    let field_decl = span(5, 8);
    let open_stmt = |kind, source| Statement {
        op: Op::BorrowOpen {
            borrow: 0,
            source,
            tail: Box::new([]),
            kind,
        },
        span: span(10, 20),
    };

    // Exclusive 不能借字段。
    let excl_field = linear_input(
        Root::Owned,
        true,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            open_stmt(BorrowKind::Exclusive, field_arg(0, 12, 18, field_decl)),
        ],
    );
    assert!(matches!(check_flow(excl_field), Err(Failure::Invalid(_))));

    // Exclusive 不能借非 Owned 根。
    let excl_shared_root = linear_input(
        Root::Shared,
        true,
        vec![open_stmt(BorrowKind::Exclusive, whole_arg(0, 12, 18))],
    );
    assert!(matches!(
        check_flow(excl_shared_root),
        Err(Failure::Invalid(_))
    ));

    // Reserved 只能预留整根，不能预留字段。
    let reserved_field = linear_input(
        Root::Owned,
        true,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            open_stmt(BorrowKind::Reserved, field_arg(0, 12, 18, field_decl)),
        ],
    );
    assert!(matches!(
        check_flow(reserved_field),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn reserved_and_iteration_source_prioritize_loan_conflict_over_move_borrowed() {
    for kind in [BorrowKind::Reserved, BorrowKind::IterationSource] {
        let input = linear_input(
            Root::Shared,
            false,
            vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 5),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: whole_arg(0, 12, 18),
                        tail: Box::new([]),
                        kind,
                    },
                    span: span(10, 20),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 1,
                        reserved_receiver: false,
                        arguments: vec![whole_arg(0, 25, 28)],
                    },
                    span: span(22, 30),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: span(32, 38),
                },
            ],
        );
        assert_eq!(
            check_flow(input),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: span(25, 28),
                conflict: Some(span(10, 20)),
            }),
            "kind={kind:?}"
        );
    }

    // 对比：普通 Shared 借用局部在 Root::Shared 上移交时仍优先报 MOVE_BORROWED。
    let shared = linear_input(
        Root::Shared,
        false,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole_arg(0, 12, 18),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: span(10, 20),
            },
            Statement {
                op: Op::CallUnit {
                    callee: 1,
                    reserved_receiver: false,
                    arguments: vec![whole_arg(0, 25, 28)],
                },
                span: span(22, 30),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: span(32, 38),
            },
        ],
    );
    assert_eq!(
        check_flow(shared),
        Err(Failure::Reject {
            code: "MOVE_BORROWED",
            local: 0,
            span: span(25, 28),
            conflict: None,
        })
    );
}

#[test]
fn exclusive_open_checks_mutability_before_availability_and_blocks_shared_read() {
    // 未初始化但不可变：先报 LOAN_IMMUTABLE，而非 LOAN_UNAVAILABLE。
    let immutable_uninit = linear_input(
        Root::Owned,
        false,
        vec![
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole_arg(0, 12, 18),
                    tail: Box::new([]),
                    kind: BorrowKind::Exclusive,
                },
                span: span(10, 20),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: span(22, 28),
            },
        ],
    );
    assert_eq!(
        check_flow(immutable_uninit),
        Err(Failure::Reject {
            code: "LOAN_IMMUTABLE",
            local: 0,
            span: span(12, 18),
            conflict: None,
        })
    );

    // 独占持有期间，共享读取（Shared 实参）也冲突。
    let read_while_excl = linear_input(
        Root::Owned,
        true,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole_arg(0, 12, 18),
                    tail: Box::new([]),
                    kind: BorrowKind::Exclusive,
                },
                span: span(10, 20),
            },
            Statement {
                op: Op::CallUnit {
                    callee: 0,
                    reserved_receiver: false,
                    arguments: vec![whole_arg(0, 25, 28)],
                },
                span: span(22, 30),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: span(32, 38),
            },
        ],
    );
    assert_eq!(
        check_flow(read_while_excl),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(25, 28),
            conflict: Some(span(10, 20)),
        })
    );
}

#[test]
fn receiver_two_phase_distinguishes_inner_return_from_call_return_and_move() {
    let mut call = receiver::Input {
        source_len: 30,
        root_mutability: &[true, false],
        receiver: whole_arg(0, 2, 5),
        operand: whole_arg(0, 8, 12),
        effect: Effect::Shared(SharedEnd::InnerReturn(span(12, 14))),
        activation: span(15, 18),
    };
    assert_eq!(receiver::check(&call), Ok(()));

    call.effect = Effect::Shared(SharedEnd::CallReturn);
    assert_eq!(
        receiver::check(&call),
        Err(Failure::Reject {
            code: "LOAN_ACTIVATION_CONFLICT",
            local: 0,
            span: span(8, 12),
            conflict: Some(span(2, 5)),
        })
    );

    call.effect = Effect::Move;
    assert_eq!(
        receiver::check(&call),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(8, 12),
            conflict: Some(span(2, 5)),
        })
    );

    // 不同根 Move 之后立即返回被移走的根报 MOVE_UNAVAILABLE。
    call.operand.local = 1;
    assert_eq!(
        receiver::check_then_return(&call, whole_arg(1, 20, 24)),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(20, 24),
            conflict: None,
        })
    );
    assert_eq!(
        receiver::check_then_return(&call, whole_arg(0, 20, 24)),
        Ok(())
    );
}
