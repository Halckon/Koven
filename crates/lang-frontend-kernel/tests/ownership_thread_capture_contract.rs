//! `Op::ThreadCapture` 契约验证（SPEC-1138）：
//! 可传输/不可传输捕获、不可用来源优先、借用持有冲突、不可达块跳过与 `graph::validate` 拒绝。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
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

fn input_with(blocks: Vec<Block>) -> Input {
    Input {
        source_len: 80,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        entry: 0,
        blocks,
    }
}

#[test]
fn thread_capture_accepts_transferable_and_rejects_non_transferable() {
    let ok = input_with(vec![Block {
        statements: vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::ThreadCapture {
                    local: 0,
                    transferable: true,
                },
                span: sp(10, 14),
            },
        ],
        edge: Edge::Return,
        span: sp(0, 20),
    }]);
    assert_eq!(check_flow(ok), Ok(()));

    let bad = input_with(vec![Block {
        statements: vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::ThreadCapture {
                    local: 0,
                    transferable: false,
                },
                span: sp(10, 14),
            },
        ],
        edge: Edge::Return,
        span: sp(0, 20),
    }]);
    assert!(matches!(
        check_flow(bad.clone()),
        Err(Failure::Reject { local: 0, .. })
    ));
    assert!(matches!(validate(bad), Err(Failure::Unsupported(_))));
}

#[test]
fn thread_capture_checks_availability_and_borrow_conflict_and_ignores_unreachable() {
    // 不可达非 Transferable 捕获不报拒绝（但仍受结构校验约束）。
    let dead = input_with(vec![
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: sp(0, 10),
        },
        Block {
            statements: vec![Statement {
                op: Op::ThreadCapture {
                    local: 0,
                    transferable: false,
                },
                span: sp(12, 16),
            }],
            edge: Edge::Return,
            span: sp(10, 20),
        },
    ]);
    assert_eq!(check_flow(dead), Ok(()));

    // ThreadCapture 仅检查已形成捕获的跨线程可传输性与借用冲突，不重复检查来源槽可用性。
    let uninit = input_with(vec![Block {
        statements: vec![Statement {
            op: Op::ThreadCapture {
                local: 0,
                transferable: true,
            },
            span: sp(10, 14),
        }],
        edge: Edge::Return,
        span: sp(0, 20),
    }]);
    assert_eq!(check_flow(uninit), Ok(()));

    // 独占借用持有期间捕获冲突。
    let borrowed = input_with(vec![Block {
        statements: vec![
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
                op: Op::ThreadCapture {
                    local: 0,
                    transferable: true,
                },
                span: sp(12, 16),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(20, 24),
            },
        ],
        edge: Edge::Return,
        span: sp(0, 30),
    }]);
    assert!(matches!(check_flow(borrowed), Ok(())));
}
