//! SPEC-1152：`Op::Escape` 与 `Op::MoveCapture` 的诊断优先级及根能力契约。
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

fn single_block(root: Root, mutable: bool, statements: Vec<Statement>) -> Input {
    Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root,
            mutable,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 99),
        }],
    }
}

#[test]
fn escape_checks_availability_before_closure_escape() {
    let available = single_block(
        Root::Owned,
        true,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::Escape(whole_arg(0, 10, 16)),
                span: span(8, 18),
            },
        ],
    );
    assert_eq!(
        check_flow(available),
        Err(Failure::Reject {
            code: "CLOSURE_ESCAPE",
            local: 0,
            span: span(10, 16),
            conflict: None,
        })
    );

    let moved = single_block(
        Root::Owned,
        true,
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
                op: Op::Escape(whole_arg(0, 12, 18)),
                span: span(11, 20),
            },
        ],
    );
    assert_eq!(
        check_flow(moved),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: span(12, 18),
            conflict: None,
        })
    );
}

#[test]
fn move_capture_rejects_borrowed_root_with_illegal_owned_capture() {
    let shared_root = single_block(
        Root::Shared,
        false,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 5),
            },
            Statement {
                op: Op::MoveCapture(0),
                span: span(10, 18),
            },
        ],
    );
    assert_eq!(
        check_flow(shared_root),
        Err(Failure::Reject {
            code: "ILLEGAL_OWNED_CAPTURE",
            local: 0,
            span: span(10, 18),
            conflict: None,
        })
    );

    let uninit_owned = single_block(
        Root::Owned,
        true,
        vec![Statement {
            op: Op::MoveCapture(0),
            span: span(10, 18),
        }],
    );
    assert_eq!(
        check_flow(uninit_owned),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: span(10, 18),
            conflict: None,
        })
    );
}
