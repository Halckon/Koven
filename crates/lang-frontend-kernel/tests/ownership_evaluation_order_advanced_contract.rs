//! SPEC-1189：`ownership::check_flow_in_evaluation_order` 的多替换嵌套登记、`needs_witness` 联合路径恢复与范围外输入契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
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

#[test]
fn multiple_registered_replacements_suppress_only_the_matching_rhs_conflict() {
    // 两个独立替换：
    // - 替换 A：target 0 (name 20..22), rhs 25..45（内部无错）
    // - 替换 B：target 1 (name 50..52), rhs 55..75（内部 Move(2)@60..64 报 MOVE_UNAVAILABLE）
    // 两者都持有共享借用；登记两个替换后，B 被其右值拒绝抑制，但 A 的右值无错，因此 A 的更早 LOAN_CONFLICT@20..22 胜出。
    // 若 A 的右值区间也包含 Move(2)@30..34 的拒绝，则 A 也被抑制，最终报 30..34 的 MOVE_UNAVAILABLE。
    let build = |error_in_a_rhs: bool| {
        let mut statements = vec![
            stmt(Op::Init(0), 1, 3),
            stmt(Op::Init(1), 4, 6),
            stmt(Op::Init(2), 7, 9),
            stmt(
                Op::BorrowOpen {
                    borrow: 0,
                    kind: BorrowKind::Shared,
                    source: arg(0, 10, 12),
                    tail: Box::new([]),
                },
                10,
                12,
            ),
            stmt(
                Op::BorrowOpen {
                    borrow: 1,
                    kind: BorrowKind::Shared,
                    source: arg(1, 13, 15),
                    tail: Box::new([]),
                },
                13,
                15,
            ),
            stmt(Op::Move(2), 16, 18),
        ];
        if error_in_a_rhs {
            statements.push(stmt(Op::Move(2), 30, 34));
        }
        statements.push(stmt(Op::ReplaceFresh(0), 20, 22));
        statements.push(stmt(Op::Move(2), 60, 64));
        statements.push(stmt(Op::ReplaceFresh(1), 50, 52));
        statements.push(stmt(Op::BorrowClose(1), 80, 82));
        statements.push(stmt(Op::BorrowClose(0), 83, 85));

        Input {
            source_len: 100,
            types: vec![TypeClass::LexicalResource],
            locals: vec![owned_local(true), owned_local(true), owned_local(false)],
            callees: Vec::new(),
            entry: 0,
            blocks: vec![Block {
                statements,
                edge: Edge::Return,
                span: span(0, 100),
            }],
        }
    };

    let replacements = [(span(20, 22), span(25, 45)), (span(50, 52), span(55, 75))];

    // A 右值无错：A 的 LOAN_CONFLICT@20..22 早于 B 的 MOVE_UNAVAILABLE@60..64。
    assert_eq!(
        check_flow_in_evaluation_order(&build(false), &[], &[], &replacements),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: span(20, 22),
                conflict: Some(span(10, 12)),
            }),
            true,
        )
    );

    // A 右值也有错（30..34）：A 与 B 均被各自右值抑制，报更早的 30..34 MOVE_UNAVAILABLE。
    assert_eq!(
        check_flow_in_evaluation_order(&build(true), &[], &[], &replacements),
        (
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 2,
                span: span(30, 34),
                conflict: None,
            }),
            true,
        )
    );
}

#[test]
fn needs_witness_recovery_respects_replacements_and_reports_first_round_false() {
    // 菱形分支使 local 0 与 local 1 在汇合块均处于 Maybe，触发 ReplaceFrom { source: 1, to: 0 } 的 needs_witness 恢复路径。
    // 分支 1：仅 Init(0)，分支 2：仅 Init(1)。合流后两槽均为 Maybe，且在分支 1 上 ReplaceFrom(1 -> 0) 报 MOVE_UNAVAILABLE@40..44。
    // 同时对 local 2 持有借用并尝试 ReplaceFresh(2)@22..25，右值区间 35..50 覆盖 ReplaceFrom 的失败。
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(true), owned_local(false), owned_local(true)],
        callees: Vec::new(),
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    stmt(Op::Init(2), 1, 5),
                    stmt(
                        Op::BorrowOpen {
                            borrow: 0,
                            kind: BorrowKind::Shared,
                            source: arg(2, 6, 10),
                            tail: Box::new([]),
                        },
                        6,
                        10,
                    ),
                ],
                edge: Edge::Branch(1, 2),
                span: span(0, 15),
            },
            Block {
                statements: vec![stmt(Op::Init(0), 16, 18)],
                edge: Edge::Goto(3),
                span: span(15, 20),
            },
            Block {
                statements: vec![stmt(Op::Init(1), 19, 21)],
                edge: Edge::Goto(3),
                span: span(18, 22),
            },
            Block {
                statements: vec![
                    stmt(
                        Op::ReplaceFrom {
                            source: arg(1, 40, 44),
                            to: 0,
                        },
                        36,
                        45,
                    ),
                    stmt(Op::ReplaceFresh(2), 22, 25),
                    stmt(Op::BorrowClose(0), 70, 75),
                ],
                edge: Edge::Return,
                span: span(22, 80),
            },
        ],
    };

    // 登记 (22..25, 35..50) 后，恢复路径同样抑制 ReplaceFresh(2)@22..25，改报 MOVE_UNAVAILABLE@40..44，且 first_round 为 false。
    assert_eq!(
        check_flow_in_evaluation_order(&input, &[], &[], &[(span(22, 25), span(35, 50))]),
        (
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(40, 44),
                conflict: None,
            }),
            false,
        )
    );

    // 未登记替换时，恢复路径保留更早的 LOAN_CONFLICT@22..25，且因进入见证恢复 first_round 仍为 false。
    assert_eq!(
        check_flow_in_evaluation_order(&input, &[], &[], &[]),
        (
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 2,
                span: span(22, 25),
                conflict: Some(span(6, 10)),
            }),
            false,
        )
    );
}

#[test]
fn invalid_or_unsupported_input_returns_error_with_first_round_false() {
    let unsupported = Input {
        source_len: 20,
        types: vec![TypeClass::Unknown],
        locals: vec![owned_local(true)],
        callees: Vec::new(),
        entry: 0,
        blocks: vec![Block {
            statements: Vec::new(),
            edge: Edge::Return,
            span: span(0, 10),
        }],
    };
    assert_eq!(
        check_flow_in_evaluation_order(&unsupported, &[], &[], &[]),
        (
            Err(Failure::Unsupported("flow requires move-only locals")),
            false
        )
    );

    let invalid = Input {
        source_len: 20,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(true)],
        callees: Vec::new(),
        entry: 1,
        blocks: vec![Block {
            statements: Vec::new(),
            edge: Edge::Return,
            span: span(0, 10),
        }],
    };
    assert_eq!(
        check_flow_in_evaluation_order(&invalid, &[], &[], &[]),
        (Err(Failure::Invalid("invalid entry block")), false)
    );
}
