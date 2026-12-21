//! SPEC-1153：`Op::ReplaceFrom` 与 `Op::ReplaceFresh` 的自赋值、不可用与可变性契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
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

fn input_with(locals: Vec<Local>, statements: Vec<Statement>) -> Input {
    Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals,
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 99),
        }],
    }
}

fn owned(mutable: bool) -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn replace_from_consumes_rhs_and_keeps_lhs_available() {
    let input = input_with(
        vec![owned(true), owned(true)],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::Init(1),
                span: span(6, 10),
            },
            Statement {
                op: Op::ReplaceFrom {
                    source: whole_arg(1, 15, 19),
                    to: 0,
                },
                span: span(11, 20),
            },
            Statement {
                op: Op::Move(0),
                span: span(21, 25),
            },
            Statement {
                op: Op::Move(1),
                span: span(26, 30),
            },
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(26, 30),
            conflict: None,
        })
    );
}

#[test]
fn replace_from_same_slot_keeps_local_available() {
    let input = input_with(
        vec![owned(true)],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::ReplaceFrom {
                    source: whole_arg(0, 10, 14),
                    to: 0,
                },
                span: span(6, 15),
            },
            Statement {
                op: Op::Move(0),
                span: span(16, 20),
            },
        ],
    );
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn replace_fresh_reinitializes_moved_slot_and_rejects_immutable_target() {
    let reinit = input_with(
        vec![owned(true)],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::Move(0),
                span: span(6, 10),
            },
            Statement {
                op: Op::ReplaceFresh(0),
                span: span(11, 15),
            },
            Statement {
                op: Op::Move(0),
                span: span(16, 20),
            },
        ],
    );
    assert_eq!(check_flow(reinit), Ok(()));

    let immutable = input_with(
        vec![owned(false)],
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::ReplaceFresh(0),
                span: span(6, 10),
            },
        ],
    );
    assert!(matches!(check_flow(immutable), Err(Failure::Invalid(_))));
}
