//! P1 / F02 `Transfer`、`BindOwn`、`ElementIndex` 与 `MoveComponent` 边界契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `Transfer`/`BindOwn` 目标槽约束、
//! `ElementIndex::Known` 不重叠共存 vs 同下标/未知下标 `LOAN_CONFLICT`，以及 `MoveComponent`
//! 拒绝移出分量但不消费整根的行为。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, ElementIndex, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn elem_arg(local: usize, span: Span, name: Span, idx: ElementIndex) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: Some(idx),
        receiver: false,
        name: Some(name),
    }
}

#[test]
fn f02_transfer_and_bind_own_enforce_ownership_and_scoped_target_rules() {
    // 合法 Transfer：local 0 移交给 local 1，随后再次 Move(0) 报 MOVE_UNAVAILABLE。
    let transfer_then_reuse = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Transfer { from: 0, to: 1 },
                    span: sp(6, 12),
                },
                Statement {
                    op: Op::Move(0),
                    span: sp(14, 18),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };
    assert_eq!(
        check_flow(transfer_then_reuse),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: sp(14, 18),
            conflict: None,
        })
    );

    // 畸形 BindOwn：未在紧邻前一条语句 StorageLive 目标不可变词法槽 -> Failure::Invalid。
    let bad_bind_own = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: true,
                root: Root::Owned,
                mutable: false,
            },
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::BindOwn { from: 0, to: 1 },
                    span: sp(6, 12),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 20),
        }],
    };
    assert!(matches!(
        check_flow(bad_bind_own),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn f02_element_index_disjoint_known_coexists_while_same_or_unknown_conflicts() {
    let build = |idx0: ElementIndex, idx1: ElementIndex| Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
        ]],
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
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![
                            elem_arg(0, sp(10, 15), sp(10, 12), idx0),
                            elem_arg(0, sp(18, 23), sp(18, 20), idx1),
                        ],
                        reserved_receiver: false,
                    },
                    span: sp(8, 26),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };

    // 不同已知下标 Known(0) 与 Known(1) 的 Inout 实参可共存。
    assert_eq!(
        check_flow(build(ElementIndex::Known(0), ElementIndex::Known(1))),
        Ok(())
    );
    // 相同已知下标或含 Unknown 下标 -> LOAN_CONFLICT。
    for pair in [
        (ElementIndex::Known(0), ElementIndex::Known(0)),
        (ElementIndex::Known(0), ElementIndex::Unknown),
    ] {
        assert_eq!(
            check_flow(build(pair.0, pair.1)),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: sp(18, 23),
                conflict: Some(sp(10, 15)),
            })
        );
    }
}

#[test]
fn f02_move_component_rejects_partial_move_and_malformed_copyable_field_fails_closed() {
    let move_only_field = Field {
        owner: 0,
        ty: 1,
        span: sp(0, 2),
    };
    let valid_reject = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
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
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::MoveComponent {
                        place: Argument {
                            local: 0,
                            span: sp(14, 20),
                            field: Some(FieldPlace {
                                field: move_only_field,
                                access: FieldAccess::ReadOnly,
                            }),
                            element: None,
                            receiver: false,
                            name: None,
                        },
                        tail: Box::new([]),
                        element: false,
                    },
                    span: sp(14, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(6, 28),
        }],
    };
    assert!(matches!(
        check_flow(valid_reject),
        Err(Failure::Reject { local: 0, .. })
    ));

    // 将 Copyable 字段投影为 MoveComponent -> Failure::Invalid。
    let copy_field_invalid = Input {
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
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::MoveComponent {
                        place: Argument {
                            local: 0,
                            span: sp(14, 20),
                            field: Some(FieldPlace {
                                field: move_only_field,
                                access: FieldAccess::ReadOnly,
                            }),
                            element: None,
                            receiver: false,
                            name: None,
                        },
                        tail: Box::new([]),
                        element: false,
                    },
                    span: sp(14, 20),
                },
            ],
            edge: Edge::Return,
            span: sp(6, 28),
        }],
    };
    assert!(matches!(
        check_flow(copy_field_invalid),
        Err(Failure::Invalid(_))
    ));
}
