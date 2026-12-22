//! 跨模块 ownership::linear 与 ownership::loop_order 边界契约测试。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, check_flow_in_loop_order, check_flow_in_loop_order_with_round, linear_diagnostics,
};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn owned_mut(ty: usize) -> Local {
    Local {
        ty,
        scoped: false,
        root: Root::Owned,
        mutable: true,
    }
}

fn call_stmt(callee: usize, arguments: Vec<Argument>, stmt_span: Span) -> Statement {
    Statement {
        op: Op::CallUnit {
            callee,
            reserved_receiver: false,
            arguments,
        },
        span: stmt_span,
    }
}

#[test]
fn linear_diagnostics_rejects_multi_block_and_preserves_independent_statement_ids() {
    let multi_block = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Goto(1),
                span: span(0, 5),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(10, 11),
            },
        ],
    };
    assert!(matches!(
        linear_diagnostics(&multi_block),
        Err(Failure::Unsupported(_))
    ));

    // 单块内先 move，后连续两次使用同一不可用值（甚至共用相同 span），
    // linear_diagnostics 应分别记录独立的 statement 下标和相同的 prior_move。
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0)],
        callees: vec![
            vec![Parameter {
                ty: 0,
                mode: Mode::Own,
            }],
            vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }],
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                call_stmt(0, vec![arg(0, 10, 14)], span(10, 15)),
                call_stmt(1, vec![arg(0, 20, 24)], span(20, 25)),
                call_stmt(0, vec![arg(0, 20, 24)], span(20, 25)),
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    let diags = linear_diagnostics(&input).unwrap();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].statement, 2);
    assert_eq!(diags[0].code, "LOAN_UNAVAILABLE");
    assert_eq!(diags[0].prior_move, Some(span(10, 14)));
    assert_eq!(diags[1].statement, 3);
    assert_eq!(diags[1].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[1].prior_move, Some(span(10, 14)));
}

#[test]
fn linear_diagnostics_skips_failed_arg_without_establishing_loan_or_move() {
    // callee 0: (own), callee 1: (shared, own, inout)
    // local 0 初始可用，local 1 初始未初始化。
    // 在同一个调用里：arg0 = shared(0) 建立借用，arg1 = own(1) 失败但不影响后续，
    // arg2 = inout(0) 仍应检测到与 arg0 的 LOAN_CONFLICT。
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0), owned_mut(0)],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
        ]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                call_stmt(
                    0,
                    vec![arg(0, 10, 12), arg(1, 14, 16), arg(0, 18, 20)],
                    span(10, 22),
                ),
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    let diags = linear_diagnostics(&input).unwrap();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[0].local, 1);
    assert_eq!(diags[0].prior_move, None);
    assert_eq!(diags[1].code, "LOAN_CONFLICT");
    assert_eq!(diags[1].local, 0);
    assert_eq!(diags[1].conflict, Some(span(10, 12)));
}

#[test]
fn loop_order_matches_check_flow_on_acyclic_and_preserves_body_move_on_backedge() {
    // 无环图：check_flow_in_loop_order_with_round 应与 check_flow 完全一致，且 first_round=true。
    let acyclic = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0)],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                call_stmt(0, vec![arg(0, 10, 14)], span(10, 15)),
                call_stmt(0, vec![arg(0, 20, 24)], span(20, 25)),
            ],
            edge: Edge::Return,
            span: span(0, 100),
        }],
    };
    let plain = check_flow(acyclic.clone());
    let (ordered, first_round) = check_flow_in_loop_order_with_round(&acyclic, &[], &[]);
    assert_eq!(plain, ordered);
    assert!(first_round);

    // 循环体内首轮 move(0)@30，无错误；回边使循环后 read(0)@40 失败，
    // 在无静音时报告 30..34（移出处），静音循环头 1 后因循环后仍可见一轮移出，照常报在使用处 30..34。
    let looped = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0)],
        callees: vec![
            vec![Parameter {
                ty: 0,
                mode: Mode::Own,
            }],
            vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }],
        ],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Goto(1),
                span: span(0, 5),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: span(10, 11),
            },
            Block {
                statements: vec![call_stmt(0, vec![arg(0, 30, 34)], span(30, 35))],
                edge: Edge::Goto(1),
                span: span(30, 36),
            },
            Block {
                statements: vec![call_stmt(1, vec![arg(0, 40, 44)], span(40, 45))],
                edge: Edge::Return,
                span: span(40, 46),
            },
        ],
    };
    // SPEC-1004：首轮检查循环出口已看到一轮循环体内的移出，因此 first_round=true 且报在 40..44。
    let (verdict_unquiet, round_unquiet) = check_flow_in_loop_order_with_round(&looped, &[], &[]);
    assert!(round_unquiet);
    assert_eq!(
        verdict_unquiet,
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(40, 44),
            conflict: None,
        })
    );
    assert_eq!(
        check_flow_in_loop_order(&looped, &[1], &[]),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(40, 44),
            conflict: None,
        })
    );
}
