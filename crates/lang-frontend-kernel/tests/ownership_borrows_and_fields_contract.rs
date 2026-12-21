//! `ownership::check_flow` 跨特性交互契约验证（SPEC-1132）：
//! 借用局部（共享/独占）与 `Write`、`MoveComponent`、`Escape`、`CallUnit`、
//! `ReplaceFresh`/`ReplaceFrom` 及 `StorageDead` 的组合行为与错误优先级。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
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

fn field_arg(local: usize, field: Field, access: FieldAccess, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: Some(FieldPlace { field, access }),
        element: None,
        receiver: false,
        name: None,
    }
}

fn base(locals: Vec<Local>, callees: Vec<Vec<Parameter>>, statements: Vec<Statement>) -> Input {
    Input {
        source_len: 120,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        callees,
        locals,
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: sp(0, 100),
        }],
    }
}

fn owned(ty: usize, mutable: bool, scoped: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn disjoint_field_shared_borrows_allow_sibling_writes_but_block_same_field_write() {
    let f_a = Field {
        owner: 0,
        ty: 1,
        span: sp(1, 2),
    };
    let f_b = Field {
        owner: 0,
        ty: 1,
        span: sp(3, 4),
    };

    // 借用 f_a 时写兄弟字段 f_b 合法。
    let sibling_write = base(
        vec![owned(0, true, false)],
        vec![],
        vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 5),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: field_arg(0, f_a, FieldAccess::Inline, sp(10, 14)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(10, 14),
            },
            Statement {
                op: Op::Write(field_arg(0, f_b, FieldAccess::Inline, sp(20, 24))),
                span: sp(20, 24),
            },
            Statement {
                op: Op::BorrowUse(0),
                span: sp(30, 34),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(40, 44),
            },
        ],
    );
    assert_eq!(check_flow(sibling_write), Ok(()));

    // 借用 f_a 时写同一字段 f_a 冲突。
    let same_field_write = base(
        vec![owned(0, true, false)],
        vec![],
        vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 5),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: field_arg(0, f_a, FieldAccess::Inline, sp(10, 14)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(10, 14),
            },
            Statement {
                op: Op::Write(field_arg(0, f_a, FieldAccess::Inline, sp(20, 24))),
                span: sp(20, 24),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(40, 44),
            },
        ],
    );
    assert!(matches!(
        check_flow(same_field_write),
        Err(Failure::Reject { local: 0, .. })
    ));
}

#[test]
fn exclusive_borrow_conflicts_with_shared_call_write_and_replace_until_closed() {
    // 独占借用期间 Shared 调用、ReplaceFresh、ReplaceFrom 均冲突；关闭后全部恢复合法。
    for conflict_stmt in [
        Statement {
            op: Op::CallUnit {
                callee: 0,
                arguments: vec![whole(0, sp(20, 24))],
                reserved_receiver: false,
            },
            span: sp(20, 24),
        },
        Statement {
            op: Op::ReplaceFresh(0),
            span: sp(20, 24),
        },
        Statement {
            op: Op::ReplaceFrom {
                source: whole(1, sp(20, 24)),
                to: 0,
            },
            span: sp(20, 24),
        },
    ] {
        let input = base(
            vec![owned(0, true, false), owned(0, true, false)],
            vec![vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }]],
            vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Init(1),
                    span: sp(5, 9),
                },
                Statement {
                    op: Op::BorrowOpen {
                        borrow: 0,
                        source: whole(0, sp(10, 14)),
                        tail: Box::new([]),
                        kind: BorrowKind::Exclusive,
                    },
                    span: sp(10, 14),
                },
                conflict_stmt,
                Statement {
                    op: Op::BorrowClose(0),
                    span: sp(40, 44),
                },
            ],
        );
        assert!(matches!(
            check_flow(input),
            Err(Failure::Reject { local: 0, .. })
        ));
    }

    let after_close = base(
        vec![owned(0, true, false), owned(0, true, false)],
        vec![vec![Parameter {
            ty: 0,
            mode: Mode::Shared,
        }]],
        vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::Init(1),
                span: sp(5, 9),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole(0, sp(10, 14)),
                    tail: Box::new([]),
                    kind: BorrowKind::Exclusive,
                },
                span: sp(10, 14),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(15, 19),
            },
            Statement {
                op: Op::CallUnit {
                    callee: 0,
                    arguments: vec![whole(0, sp(20, 24))],
                    reserved_receiver: false,
                },
                span: sp(20, 24),
            },
            Statement {
                op: Op::ReplaceFrom {
                    source: whole(1, sp(30, 34)),
                    to: 0,
                },
                span: sp(30, 34),
            },
            Statement {
                op: Op::ReplaceFresh(0),
                span: sp(40, 44),
            },
        ],
    );
    assert_eq!(check_flow(after_close), Ok(()));
}

#[test]
fn move_component_and_escape_priority_rules() {
    let f = Field {
        owner: 0,
        ty: 0,
        span: sp(1, 2),
    };

    // MoveComponent 在借用持有期间冲突优先于 MOVE_COMPONENT / MOVE_ELEMENT。
    let held_then_move_comp = base(
        vec![owned(0, true, false)],
        vec![],
        vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole(0, sp(10, 14)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(10, 14),
            },
            Statement {
                op: Op::MoveComponent {
                    place: field_arg(0, f, FieldAccess::Inline, sp(20, 24)),
                    tail: Box::new([]),
                    element: false,
                },
                span: sp(20, 24),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(30, 34),
            },
        ],
    );
    assert!(matches!(
        check_flow(held_then_move_comp),
        Err(Failure::Reject {
            local: 0,
            conflict: Some(_),
            ..
        })
    ));

    // 无借用但根不可用时，Escape 先报 MOVE_UNAVAILABLE 而不是 CLOSURE_ESCAPE。
    let uninit_escape = base(
        vec![owned(0, true, false)],
        vec![],
        vec![Statement {
            op: Op::Escape(whole(0, sp(10, 14))),
            span: sp(10, 14),
        }],
    );
    assert!(matches!(
        check_flow(uninit_escape),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            ..
        })
    ));

    // 根可用时，Escape 报 CLOSURE_ESCAPE。
    let init_escape = base(
        vec![owned(0, true, false)],
        vec![],
        vec![
            Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::Escape(whole(0, sp(10, 14))),
                span: sp(10, 14),
            },
        ],
    );
    assert!(matches!(
        check_flow(init_escape),
        Err(Failure::Reject {
            code: "CLOSURE_ESCAPE",
            local: 0,
            ..
        })
    ));
}

#[test]
fn storage_dead_while_borrow_held_conflicts_until_closed() {
    let input = base(
        vec![owned(0, true, true)],
        vec![],
        vec![
            Statement {
                op: Op::StorageLive(0),
                span: sp(0, 4),
            },
            Statement {
                op: Op::Init(0),
                span: sp(5, 9),
            },
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: whole(0, sp(10, 14)),
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: sp(10, 14),
            },
            Statement {
                op: Op::StorageDead(0),
                span: sp(20, 24),
            },
            Statement {
                op: Op::BorrowClose(0),
                span: sp(30, 34),
            },
        ],
    );
    assert!(matches!(
        check_flow(input),
        Err(Failure::Reject { local: 0, .. })
    ));
}
