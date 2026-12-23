//! P1 / K02 `scoped` 存储生命周期、循环回边二轮判定与跨块借用内核契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `StorageLive`/`StorageDead` 畸形序 fail-closed、
//! 循环回边在 `check_flow` 与 `check_flow_in_loop_order_with_round` 的首/次轮判定一致，
//! 以及循环内借用打开/关闭与冲突检测。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, check_flow_in_loop_order_with_round};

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

fn owned_local(ty: usize, scoped: bool, mutable: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn k02_scoped_storage_lifecycle_and_malformed_order_fail_closed() {
    // 合法：StorageLive -> Init -> Move -> StorageDead -> Return。
    let valid_scoped = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, true, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::StorageLive(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Init(0),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(12, 16),
                },
                Statement {
                    op: Op::StorageDead(0),
                    span: sp(18, 22),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };
    assert_eq!(check_flow(valid_scoped), Ok(()));

    // 畸形 1：未 StorageLive 直接 Init -> Failure::Invalid。
    let init_before_live = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![owned_local(0, true, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            }],
            edge: Edge::Return,
            span: sp(0, 16),
        }],
    };
    assert!(matches!(
        check_flow(init_before_live),
        Err(Failure::Invalid(_))
    ));

    // 畸形 2：StorageDead 之后继续 Move -> Failure::Invalid。
    let move_after_dead = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![owned_local(0, true, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::StorageLive(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Init(0),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::StorageDead(0),
                    span: sp(12, 16),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(18, 22),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };
    assert!(matches!(
        check_flow(move_after_dead),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn k02_loop_backedge_second_round_move_and_reinit_parity() {
    // 循环体（block 2）移出 local 0 后回到循环头（block 1），未重赋：首轮合法、二轮报 MOVE_UNAVAILABLE。
    let loop_move = || Input {
        source_len: 96,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, false, true)],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Goto(1),
                span: sp(0, 8),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(10, 14),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(16, 20),
                }],
                edge: Edge::Goto(1),
                span: sp(16, 28),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(30, 36),
            },
        ],
    };

    let expected = Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span: sp(16, 20),
        conflict: None,
    });
    assert_eq!(check_flow(loop_move()), expected);
    assert_eq!(
        check_flow_in_loop_order_with_round(&loop_move(), &[2], &[]),
        (expected, false)
    );

    // 循环体移出后在回边前 ReplaceFresh(0) 重赋 -> 双入口均接受。
    let mut loop_reinit = loop_move();
    loop_reinit.blocks[2].statements.push(Statement {
        op: Op::ReplaceFresh(0),
        span: sp(22, 26),
    });
    assert_eq!(check_flow(loop_reinit.clone()), Ok(()));
    assert_eq!(
        check_flow_in_loop_order_with_round(&loop_reinit, &[2], &[]),
        (Ok(()), false)
    );
}

#[test]
fn k02_loop_body_borrow_open_close_and_conflict_contract() {
    let build = |move_before_close: bool| {
        let mut stmts = vec![
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole(0, sp(16, 20)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(16, 20),
            },
            Statement {
                op: Op::BorrowUse(0),
                span: sp(22, 26),
            },
        ];
        if move_before_close {
            stmts.push(Statement {
                op: Op::Move(0),
                span: sp(28, 32),
            });
            stmts.push(Statement {
                op: Op::BorrowUse(0),
                span: sp(34, 38),
            });
        }
        stmts.push(Statement {
            op: Op::BorrowClose(0),
            span: sp(40, 44),
        });
        Input {
            source_len: 96,
            types: vec![TypeClass::PureMoveOnly],
            callees: vec![],
            locals: vec![owned_local(0, false, false)],
            entry: 0,
            blocks: vec![
                Block {
                    statements: vec![Statement {
                        op: Op::Init(0),
                        span: sp(0, 4),
                    }],
                    edge: Edge::Goto(1),
                    span: sp(0, 8),
                },
                Block {
                    statements: vec![],
                    edge: Edge::Branch(2, 3),
                    span: sp(10, 14),
                },
                Block {
                    statements: stmts,
                    edge: Edge::Goto(1),
                    span: sp(16, 48),
                },
                Block {
                    statements: vec![],
                    edge: Edge::Return,
                    span: sp(50, 56),
                },
            ],
        }
    };

    // 循环体内正常 BorrowOpen -> BorrowUse -> BorrowClose 后回边 -> 接受。
    assert_eq!(check_flow(build(false)), Ok(()));
    // 借用尚未关闭时尝试 Move(0) -> LOAN_CONFLICT 且冲突来源为 BorrowOpen 区间。
    assert_eq!(
        check_flow(build(true)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: sp(28, 32),
            conflict: Some(sp(16, 20)),
        })
    );
}
