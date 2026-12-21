//! SPEC-1150：`Op::CallSharedFieldOwn` 在不同求值顺序与独占借用下的契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, Input, Local, Mode, Op, Parameter, Root, Span,
    Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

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

fn copyable_field() -> Field {
    Field {
        owner: 0,
        ty: 1,
        span: span(1, 4),
    }
}

fn base_input(callee_modes: [Mode; 2], statements: Vec<Statement>) -> Input {
    Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![vec![
            Parameter {
                ty: if callee_modes[0] == Mode::Shared {
                    1
                } else {
                    0
                },
                mode: callee_modes[0],
            },
            Parameter {
                ty: if callee_modes[1] == Mode::Shared {
                    1
                } else {
                    0
                },
                mode: callee_modes[1],
            },
        ]],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 99),
        }],
    }
}

#[test]
fn shared_field_then_own_whole_on_same_local_conflicts_with_earlier_borrow() {
    let input = base_input(
        [Mode::Shared, Mode::Own],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(5, 9),
            },
            Statement {
                op: Op::CallSharedFieldOwn {
                    callee: 0,
                    arguments: [whole_arg(0, 12, 16), whole_arg(0, 18, 22)],
                    field: copyable_field(),
                },
                span: span(10, 25),
            },
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(18, 22),
            conflict: Some(span(12, 16)),
        })
    );
}

#[test]
fn own_whole_then_shared_field_on_same_local_is_rejected_unavailable() {
    let input = base_input(
        [Mode::Own, Mode::Shared],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(5, 9),
            },
            Statement {
                op: Op::CallSharedFieldOwn {
                    callee: 0,
                    arguments: [whole_arg(0, 12, 16), whole_arg(0, 18, 22)],
                    field: copyable_field(),
                },
                span: span(10, 25),
            },
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(18, 22),
            conflict: None,
        })
    );
}

#[test]
fn shared_field_own_while_exclusive_borrow_held_conflicts() {
    let input = base_input(
        [Mode::Shared, Mode::Own],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(5, 9),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole_arg(0, 12, 16),
                    tail: Box::new([]),
                    kind: BorrowKind::Exclusive,
                },
                span: span(10, 20),
            },
            Statement {
                op: Op::CallSharedFieldOwn {
                    callee: 0,
                    arguments: [whole_arg(0, 24, 28), whole_arg(0, 30, 34)],
                    field: copyable_field(),
                },
                span: span(22, 36),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: span(38, 44),
            },
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(24, 28),
            conflict: Some(span(10, 20)),
        })
    );
}
