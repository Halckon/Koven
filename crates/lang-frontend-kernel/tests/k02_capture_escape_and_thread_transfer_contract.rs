//! P1 / K02 `MoveCapture`、`Escape` 与 `ThreadCapture` 闭包捕获/逃逸/跨线程内核契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `MoveCapture` 消费自有根与拒绝共享根（`ILLEGAL_OWNED_CAPTURE`）、
//! `Escape` 先查根可用性再报 `CLOSURE_ESCAPE`，以及 `ThreadCapture` 的 `transferable` 能力门禁。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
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
fn k02_move_capture_accepts_owned_root_and_rejects_shared_root() {
    let build = |root: Root, extra_move: bool| {
        let mut stmts = vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::MoveCapture(0),
                span: sp(8, 12),
            },
        ];
        if extra_move {
            stmts.push(Statement {
                op: Op::Move(0),
                span: sp(16, 20),
            });
        }
        Input {
            source_len: 40,
            types: vec![TypeClass::PureMoveOnly],
            callees: vec![],
            locals: vec![Local {
                ty: 0,
                scoped: false,
                root,
                mutable: false,
            }],
            entry: 0,
            blocks: vec![Block {
                statements: stmts,
                edge: Edge::Return,
                span: sp(0, 28),
            }],
        }
    };

    // 自有根单次 MoveCapture 接受；随后再次 Move 报 MOVE_UNAVAILABLE。
    assert_eq!(check_flow(build(Root::Owned, false)), Ok(()));
    assert_eq!(
        check_flow(build(Root::Owned, true)),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: sp(16, 20),
            conflict: None,
        })
    );

    // 共享根 MoveCapture 报 ILLEGAL_OWNED_CAPTURE。
    assert_eq!(
        check_flow(build(Root::Shared, false)),
        Err(Failure::Reject {
            code: "ILLEGAL_OWNED_CAPTURE",
            local: 0,
            span: sp(8, 12),
            conflict: None,
        })
    );
}

#[test]
fn k02_escape_checks_availability_before_closure_escape_rejection() {
    let build = |move_before_escape: bool| {
        let mut stmts = vec![Statement {
            op: Op::Init(0),
            span: sp(0, 4),
        }];
        if move_before_escape {
            stmts.push(Statement {
                op: Op::Move(0),
                span: sp(8, 12),
            });
        }
        stmts.push(Statement {
            op: Op::Escape(whole(0, sp(16, 20))),
            span: sp(16, 20),
        });
        Input {
            source_len: 40,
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
                span: sp(0, 28),
            }],
        }
    };

    // 可用借用闭包逃逸 -> CLOSURE_ESCAPE。
    assert_eq!(
        check_flow(build(false)),
        Err(Failure::Reject {
            code: "CLOSURE_ESCAPE",
            local: 0,
            span: sp(16, 20),
            conflict: None,
        })
    );

    // 已移出根再逃逸 -> 先报 MOVE_UNAVAILABLE。
    assert_eq!(
        check_flow(build(true)),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: sp(16, 20),
            conflict: None,
        })
    );
}

#[test]
fn k02_thread_capture_enforces_transferable_capability() {
    let build = |transferable: bool| Input {
        source_len: 40,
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
                    op: Op::MoveCapture(0),
                    span: sp(8, 12),
                },
                Statement {
                    op: Op::ThreadCapture {
                        local: 0,
                        transferable,
                    },
                    span: sp(14, 22),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 28),
        }],
    };

    assert_eq!(check_flow(build(true)), Ok(()));
    assert!(matches!(
        check_flow(build(false)),
        Err(Failure::Reject {
            local: 0,
            span,
            ..
        }) if span == sp(14, 22)
    ));
}
