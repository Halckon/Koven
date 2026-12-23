//! P1 / K02 字段重借、互斥写入可写性与活跃字段借用阻塞整根移动内核契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对不同一级字段的 `Shared` 借用与 `Write` 共存、
//! 同字段冲突拒绝、`FieldAccess::Inline`/`ReadOnly` 与 `Root::Shared` 可写性检查，以及活跃字段借用
//! 释放前后对整根 `Move` 的放行与拒绝。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Op, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn field_arg(local: usize, span: Span, field: Field, access: FieldAccess) -> Argument {
    Argument {
        local,
        span,
        field: Some(FieldPlace { field, access }),
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn k02_disjoint_field_borrow_and_write_coexist_while_same_field_conflicts() {
    let field_a = Field {
        owner: 0,
        ty: 1,
        span: sp(0, 2),
    };
    let field_b = Field {
        owner: 0,
        ty: 1,
        span: sp(3, 5),
    };

    let build = |write_field: Field| Input {
        source_len: 96,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        callees: vec![],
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
                    span: sp(10, 14),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: field_arg(0, sp(16, 22), field_a, FieldAccess::Inline),
                        tail: Box::new([]),
                        kind: BorrowKind::Shared,
                    },
                    span: sp(16, 22),
                },
                Statement {
                    op: Op::Write(field_arg(0, sp(24, 30), write_field, FieldAccess::Inline)),
                    span: sp(24, 30),
                },
                Statement {
                    op: Op::BorrowUse(0),
                    span: sp(32, 36),
                },
                Statement {
                    op: Op::BorrowClose(0),
                    span: sp(38, 42),
                },
            ],
            edge: Edge::Return,
            span: sp(10, 48),
        }],
    };

    // 借用 field_a 期间写入不重叠的 field_b -> 接受。
    assert_eq!(check_flow(build(field_b)), Ok(()));
    // 借用 field_a 期间写入同一字段 field_a -> LOAN_CONFLICT。
    assert_eq!(
        check_flow(build(field_a)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: sp(24, 30),
            conflict: Some(sp(16, 22)),
        })
    );
}

#[test]
fn k02_field_write_enforces_mutability_and_root_capability() {
    let f = Field {
        owner: 0,
        ty: 1,
        span: sp(0, 2),
    };
    let build = |root: Root, mutable: bool, access: FieldAccess| Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        callees: vec![],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root,
            mutable,
        }],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(10, 14),
                },
                Statement {
                    op: Op::Write(field_arg(0, sp(16, 22), f, access)),
                    span: sp(16, 22),
                },
            ],
            edge: Edge::Return,
            span: sp(10, 30),
        }],
    };

    // 可变 Owned 根的 Inline 字段可写；不可变根的 Payload 字段亦可写。
    assert_eq!(
        check_flow(build(Root::Owned, true, FieldAccess::Inline)),
        Ok(())
    );
    assert_eq!(
        check_flow(build(Root::Owned, false, FieldAccess::Payload)),
        Ok(())
    );

    // 不可变根的 Inline 字段、ReadOnly 字段，以及 Shared 根的 Payload 字段均须拒绝。
    for (root, mutable, access) in [
        (Root::Owned, false, FieldAccess::Inline),
        (Root::Owned, true, FieldAccess::ReadOnly),
        (Root::Shared, false, FieldAccess::Payload),
    ] {
        assert!(
            matches!(
                check_flow(build(root, mutable, access)),
                Err(Failure::Reject { .. })
            ),
            "expected reject for ({root:?}, {mutable}, {access:?})"
        );
    }
}

#[test]
fn k02_whole_root_move_blocked_by_active_field_borrow_until_close() {
    let f = Field {
        owner: 0,
        ty: 1,
        span: sp(0, 2),
    };
    let build = |close_before_move: bool| {
        let mut stmts = vec![
            Statement {
                op: Op::Init(0),
                span: sp(10, 14),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: field_arg(0, sp(16, 22), f, FieldAccess::ReadOnly),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(16, 22),
            },
            Statement {
                op: Op::BorrowUse(0),
                span: sp(24, 28),
            },
        ];
        if close_before_move {
            stmts.push(Statement {
                op: Op::BorrowClose(0),
                span: sp(30, 34),
            });
            stmts.push(Statement {
                op: Op::Move(0),
                span: sp(36, 40),
            });
        } else {
            stmts.push(Statement {
                op: Op::Move(0),
                span: sp(30, 34),
            });
            stmts.push(Statement {
                op: Op::BorrowClose(0),
                span: sp(36, 40),
            });
        }
        Input {
            source_len: 64,
            types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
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
                span: sp(10, 48),
            }],
        }
    };

    assert_eq!(check_flow(build(true)), Ok(()));
    assert_eq!(
        check_flow(build(false)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: sp(30, 34),
            conflict: Some(sp(16, 22)),
        })
    );
}
