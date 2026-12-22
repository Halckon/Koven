//! SPEC-1205：`ownership::check_flow_in_evaluation_order` 的替换求值次序、跨块右值拒绝抑制与循环首轮标记契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::check_flow_in_evaluation_order;

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

const fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: span(start, end),
    }
}

fn owned_local(mutable: bool) -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable,
    }
}

/// 构造 `local 0` 持有共享借用（10..15）、`ReplaceFresh(0)` 落在更早源码区间（22..25），
/// 右值语句落在 `rhs_move_at`（默认 40..45）的单块输入。
fn replace_with_borrow_input(pre_move_rhs_local: bool, rhs_move_at: (usize, usize)) -> Input {
    let mut statements = vec![
        stmt(Op::Init(0), 1, 5),
        stmt(Op::Init(1), 6, 9),
        stmt(
            Op::BorrowOpen {
                borrow: 0,
                kind: BorrowKind::Shared,
                source: arg(0, 10, 15),
                tail: Box::new([]),
            },
            10,
            15,
        ),
    ];
    if pre_move_rhs_local {
        statements.push(stmt(Op::Move(1), 16, 20));
    }
    statements.push(stmt(Op::Move(1), rhs_move_at.0, rhs_move_at.1));
    statements.push(stmt(Op::ReplaceFresh(0), 22, 25));
    statements.push(stmt(Op::BorrowClose(0), 70, 75));

    Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(true), owned_local(false)],
        callees: Vec::new(),
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 100),
        }],
    }
}

#[test]
fn registered_replace_fresh_defers_to_rhs_rejection_while_unregistered_keeps_target_conflict() {
    let input = replace_with_borrow_input(true, (40, 45));
    let target_name = span(22, 25);
    let rhs_span = span(30, 60);

    // 未登记替换次序时，源码区间更靠前的 ReplaceFresh(0) LOAN_CONFLICT 胜出。
    assert_eq!(
        check_flow_in_evaluation_order(&input, &[], &[], &[]),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: target_name,
                conflict: Some(span(10, 15)),
            }),
            true,
        )
    );

    // 登记 (target_name, rhs_span) 后，右值区间内的 MOVE_UNAVAILABLE 抑制本次目标冲突。
    assert_eq!(
        check_flow_in_evaluation_order(&input, &[], &[], &[(target_name, rhs_span)]),
        (
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(40, 45),
                conflict: None,
            }),
            true,
        )
    );
}

#[test]
fn registered_replace_fresh_without_rhs_error_or_invalid_span_preserves_loan_conflict() {
    let target_name = span(22, 25);
    let rhs_span = span(30, 60);

    // 右值本身合法时，登记替换不抑制 ReplaceFresh(0) 的 LOAN_CONFLICT。
    let clean_rhs = replace_with_borrow_input(false, (40, 45));
    assert_eq!(
        check_flow_in_evaluation_order(&clean_rhs, &[], &[], &[(target_name, rhs_span)]),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: target_name,
                conflict: Some(span(10, 15)),
            }),
            true,
        )
    );

    // 拒绝落在右值区间之外（65..68 > rhs_span.end）时，不抑制目标冲突，较早的目标冲突胜出。
    let outside_rhs = replace_with_borrow_input(true, (65, 68));
    assert_eq!(
        check_flow_in_evaluation_order(&outside_rhs, &[], &[], &[(target_name, rhs_span)]),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: target_name,
                conflict: Some(span(10, 15)),
            }),
            true,
        )
    );

    // 非法登记区间（name.end > rhs.start、空 rhs 或 rhs.end > source_len）会被忽略。
    let with_rhs_error = replace_with_borrow_input(true, (40, 45));
    for invalid in [
        (target_name, span(24, 60)),
        (target_name, span(30, 30)),
        (target_name, span(30, 101)),
    ] {
        assert_eq!(
            check_flow_in_evaluation_order(&with_rhs_error, &[], &[], &[invalid]),
            (
                Err(Failure::Reject {
                    code: "LOAN_CONFLICT",
                    local: 0,
                    span: target_name,
                    conflict: Some(span(10, 15)),
                }),
                true,
            ),
            "invalid registration {invalid:?} should be ignored"
        );
    }
}

#[test]
fn cross_block_rhs_rejection_and_loop_order_interaction() {
    // 跨块右值（如 if 表达式）：汇合块 3 的 ReplaceFresh(0)@22..25 与分支块 2 的 MOVE_UNAVAILABLE@45..50。
    let cross_block = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(true), owned_local(false)],
        callees: Vec::new(),
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    stmt(Op::Init(0), 1, 5),
                    stmt(Op::Init(1), 6, 9),
                    stmt(
                        Op::BorrowOpen {
                            borrow: 0,
                            kind: BorrowKind::Shared,
                            source: arg(0, 10, 15),
                            tail: Box::new([]),
                        },
                        10,
                        15,
                    ),
                    stmt(Op::Move(1), 16, 20),
                ],
                edge: Edge::Branch(1, 2),
                span: span(0, 30),
            },
            Block {
                statements: Vec::new(),
                edge: Edge::Goto(3),
                span: span(30, 40),
            },
            Block {
                statements: vec![stmt(Op::Move(1), 45, 50)],
                edge: Edge::Goto(3),
                span: span(40, 60),
            },
            Block {
                statements: vec![
                    stmt(Op::ReplaceFresh(0), 22, 25),
                    stmt(Op::BorrowClose(0), 70, 75),
                ],
                edge: Edge::Return,
                span: span(60, 80),
            },
        ],
    };

    assert_eq!(
        check_flow_in_evaluation_order(&cross_block, &[], &[], &[(span(22, 25), span(30, 60))]),
        (
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(45, 50),
                conflict: None,
            }),
            true,
        )
    );
    assert_eq!(
        check_flow_in_evaluation_order(&cross_block, &[], &[], &[]),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: span(22, 25),
                conflict: Some(span(10, 15)),
            }),
            true,
        )
    );

    // 循环回边拒绝：first_round 为 false 且报在循环体移出处；静音循环头 1 后接受。
    let looped = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(true)],
        callees: vec![
            vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }],
            vec![Parameter {
                ty: 0,
                mode: Mode::Own,
            }],
        ],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 1, 5)],
                edge: Edge::Goto(1),
                span: span(0, 10),
            },
            Block {
                statements: Vec::new(),
                edge: Edge::Branch(2, 3),
                span: span(10, 15),
            },
            Block {
                statements: vec![
                    stmt(
                        Op::CallUnit {
                            callee: 0,
                            arguments: vec![arg(0, 21, 23)],
                            reserved_receiver: false,
                        },
                        20,
                        24,
                    ),
                    stmt(
                        Op::CallUnit {
                            callee: 1,
                            arguments: vec![arg(0, 31, 33)],
                            reserved_receiver: false,
                        },
                        30,
                        34,
                    ),
                ],
                edge: Edge::Goto(1),
                span: span(15, 40),
            },
            Block {
                statements: Vec::new(),
                edge: Edge::Return,
                span: span(40, 50),
            },
        ],
    };

    assert_eq!(
        check_flow_in_evaluation_order(&looped, &[], &[(1, 2)], &[]),
        (
            Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                local: 0,
                span: span(31, 33),
                conflict: None,
            }),
            false,
        )
    );
    assert_eq!(
        check_flow_in_evaluation_order(&looped, &[1], &[(1, 2)], &[]),
        (Ok(()), false)
    );
}
