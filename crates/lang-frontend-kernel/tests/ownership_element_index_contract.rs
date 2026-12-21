//! SPEC-1151：`ElementIndex::Known`/`Unknown` 在同次调用中的重叠与分离契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, ElementIndex, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn elem_arg(local: usize, start: usize, end: usize, element: ElementIndex) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: Some(element),
        receiver: false,
        name: None,
    }
}

fn call_input(modes: [Mode; 2], args: [Argument; 2]) -> Input {
    Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: modes[0],
            },
            Parameter {
                ty: 0,
                mode: modes[1],
            },
        ]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 5),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: args.to_vec(),
                    },
                    span: span(10, 40),
                },
            ],
            edge: Edge::Return,
            span: span(0, 99),
        }],
    }
}

#[test]
fn distinct_known_elements_allow_simultaneous_inout_calls() {
    let input = call_input(
        [Mode::Inout, Mode::Inout],
        [
            elem_arg(0, 12, 18, ElementIndex::Known(0)),
            elem_arg(0, 20, 26, ElementIndex::Known(1)),
        ],
    );
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn same_known_element_inout_conflicts() {
    let input = call_input(
        [Mode::Inout, Mode::Inout],
        [
            elem_arg(0, 12, 18, ElementIndex::Known(2)),
            elem_arg(0, 20, 26, ElementIndex::Known(2)),
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(20, 26),
            conflict: Some(span(12, 18)),
        })
    );
}

#[test]
fn unknown_element_conservatively_conflicts_with_known_element() {
    let input = call_input(
        [Mode::Inout, Mode::Shared],
        [
            elem_arg(0, 12, 18, ElementIndex::Known(0)),
            elem_arg(0, 20, 26, ElementIndex::Unknown),
        ],
    );
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(20, 26),
            conflict: Some(span(12, 18)),
        })
    );
}
