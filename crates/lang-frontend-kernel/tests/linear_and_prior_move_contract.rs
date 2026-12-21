//! `ownership::linear_diagnostics`、`unique_prior_move`、`common_prior_move` 与
//! `check_flow_in_loop_order_with_round` 契约验证（SPEC-1129）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, check_flow_in_loop_order, check_flow_in_loop_order_with_round, common_prior_move,
    linear_diagnostics, unique_prior_move,
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn arg(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn base(locals: usize, callees: Vec<Vec<Parameter>>, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 120,
        types: vec![TypeClass::LexicalResource],
        callees,
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            };
            locals
        ],
        entry: 0,
        blocks,
    }
}

#[test]
fn linear_diagnostics_rejects_non_single_return_block() {
    let two_blocks = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span: sp(0, 10),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(10, 20),
            },
        ],
    );
    assert!(matches!(
        linear_diagnostics(&two_blocks),
        Err(Failure::Unsupported(_))
    ));

    let self_loop = base(
        1,
        vec![],
        vec![Block {
            statements: vec![],
            edge: Edge::Goto(0),
            span: sp(0, 10),
        }],
    );
    assert!(matches!(
        linear_diagnostics(&self_loop),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn linear_diagnostics_tracks_prior_move_and_forgets_on_reinit() {
    let s_init = sp(0, 4);
    let s_move1 = sp(10, 14);
    let s_use1 = sp(20, 24);
    let s_call = sp(28, 42);
    let s_use2 = sp(30, 34);
    let s_use3 = sp(36, 40);
    let s_reinit = sp(50, 54);
    let s_move2 = sp(60, 64);
    let s_use4 = sp(70, 74);

    let input = base(
        2,
        vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
        ]],
        vec![Block {
            statements: vec![
                // 0: 未初始化读取 -> prior_move 为 None
                Statement {
                    op: Op::Move(1),
                    span: sp(5, 9),
                },
                // 1: Init(0)
                Statement {
                    op: Op::Init(0),
                    span: s_init,
                },
                // 2: Move(0) @ s_move1
                Statement {
                    op: Op::Move(0),
                    span: s_move1,
                },
                // 3: Move(0) @ s_use1 -> MOVE_UNAVAILABLE, prior_move = Some(s_move1)
                Statement {
                    op: Op::Move(0),
                    span: s_use1,
                },
                // 4: CallUnit(Own 0 @ s_use2, Shared 0 @ s_use3) -> 连续记录两次拒绝
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![arg(0, s_use2), arg(0, s_use3)],
                        reserved_receiver: false,
                    },
                    span: s_call,
                },
                // 5: ReplaceFresh(0) -> 清除旧 prior_move 并重新可用
                Statement {
                    op: Op::ReplaceFresh(0),
                    span: s_reinit,
                },
                // 6: Transfer { from: 0, to: 1 } @ s_move2
                Statement {
                    op: Op::Transfer { from: 0, to: 1 },
                    span: s_move2,
                },
                // 7: Move(0) @ s_use4 -> MOVE_UNAVAILABLE, prior_move = Some(s_move2)
                Statement {
                    op: Op::Move(0),
                    span: s_use4,
                },
            ],
            edge: Edge::Return,
            span: sp(0, 80),
        }],
    );

    let diags = linear_diagnostics(&input).expect("single return block should succeed");
    assert_eq!(diags.len(), 5);

    assert_eq!(diags[0].statement, 0);
    assert_eq!(diags[0].local, 1);
    assert_eq!(diags[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[0].prior_move, None);

    assert_eq!(diags[1].statement, 3);
    assert_eq!(diags[1].local, 0);
    assert_eq!(diags[1].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[1].prior_move, Some(s_move1));

    assert_eq!(diags[2].statement, 4);
    assert_eq!(diags[2].span, s_use2);
    assert_eq!(diags[2].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[2].prior_move, Some(s_move1));

    assert_eq!(diags[3].statement, 4);
    assert_eq!(diags[3].span, s_use3);
    assert_eq!(diags[3].code, "LOAN_UNAVAILABLE");
    assert_eq!(diags[3].prior_move, Some(s_move1));

    assert_eq!(diags[4].statement, 7);
    assert_eq!(diags[4].span, s_use4);
    assert_eq!(diags[4].code, "MOVE_UNAVAILABLE");
    assert_eq!(diags[4].prior_move, Some(s_move2));
}

#[test]
fn unique_and_common_prior_move_agree_and_diverge_as_specified() {
    let s_move_a = sp(10, 14);
    let s_move_b = sp(20, 24);
    let s_use_1 = sp(30, 34);
    let s_use_2 = sp(40, 44);

    // 1. 单次移动 + 单次失败：两者均返回 Some(s_move_a)。
    let single = base(
        1,
        vec![],
        vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Move(0),
                    span: s_move_a,
                },
                Statement {
                    op: Op::Move(0),
                    span: s_use_1,
                },
            ],
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    );
    assert_eq!(unique_prior_move(&single), Ok(Some(s_move_a)));
    assert_eq!(common_prior_move(&single), Ok(Some(s_move_a)));

    // 2. 分支各移动一次（不同站点）后合流使用：两者均返回 None。
    let conflicting_sites = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_move_a,
                }],
                edge: Edge::Goto(3),
                span: sp(8, 16),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_move_b,
                }],
                edge: Edge::Goto(3),
                span: sp(16, 26),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_use_1,
                }],
                edge: Edge::Return,
                span: sp(26, 36),
            },
        ],
    );
    assert_eq!(unique_prior_move(&conflicting_sites), Ok(None));
    assert_eq!(common_prior_move(&conflicting_sites), Ok(None));

    // 3. 仅一臂移动后合流使用：唯一消费点为 Some(s_move_a)。
    let single_arm = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_move_a,
                }],
                edge: Edge::Goto(3),
                span: sp(8, 16),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(16, 26),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_use_1,
                }],
                edge: Edge::Return,
                span: sp(26, 36),
            },
        ],
    );
    assert_eq!(unique_prior_move(&single_arm), Ok(Some(s_move_a)));
    assert_eq!(common_prior_move(&single_arm), Ok(Some(s_move_a)));

    // 4. 两个不同分支分别在 s_use_1 与 s_use_2 失败，但都源于同一移动站点 s_move_a：
    //    unique_prior_move 要求单一失败操作（返回 None），common_prior_move 返回 Some(s_move_a)。
    let two_failures_same_origin = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: sp(0, 4),
                    },
                    Statement {
                        op: Op::Move(0),
                        span: s_move_a,
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: sp(0, 16),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_use_1,
                }],
                edge: Edge::Return,
                span: sp(26, 36),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: s_use_2,
                }],
                edge: Edge::Return,
                span: sp(36, 46),
            },
        ],
    );
    assert_eq!(unique_prior_move(&two_failures_same_origin), Ok(None));
    assert_eq!(
        common_prior_move(&two_failures_same_origin),
        Ok(Some(s_move_a))
    );

    // 5. 未初始化使用：无先前移动，返回 None。
    let uninit = base(
        1,
        vec![],
        vec![Block {
            statements: vec![Statement {
                op: Op::Move(0),
                span: s_use_1,
            }],
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    );
    assert_eq!(unique_prior_move(&uninit), Ok(None));
    assert_eq!(common_prior_move(&uninit), Ok(None));

    // 6. ReplaceFrom 的先前消费点定位到 RHS 操作数区间。
    let s_rhs = sp(14, 18);
    let replace_from = base(
        2,
        vec![],
        vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(1),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::ReplaceFrom {
                        source: arg(1, s_rhs),
                        to: 0,
                    },
                    span: sp(10, 20),
                },
                Statement {
                    op: Op::Move(1),
                    span: s_use_1,
                },
            ],
            edge: Edge::Return,
            span: sp(0, 40),
        }],
    );
    assert_eq!(unique_prior_move(&replace_from), Ok(Some(s_rhs)));
    assert_eq!(common_prior_move(&replace_from), Ok(Some(s_rhs)));
}

#[test]
fn loop_order_check_matches_check_flow_and_distinguishes_round() {
    // quiet loop：仅循环头初始化后分支返回，无跨回边消费。
    let quiet = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Goto(1),
                span: sp(0, 6),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(6, 12),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span: sp(12, 18),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(18, 24),
            },
        ],
    );
    assert_eq!(check_flow(quiet.clone()), Ok(()));
    assert_eq!(
        check_flow_in_loop_order(&quiet.clone(), &[], &[(2, 1)]),
        Ok(())
    );
    assert_eq!(
        check_flow_in_loop_order_with_round(&quiet, &[], &[(2, 1)]),
        (Ok(()), false)
    );

    // 首轮拒绝：循环前未初始化，循环体内首轮即 Move(0)。
    let first_round_reject = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span: sp(0, 6),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(6, 12),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(14, 18),
                }],
                edge: Edge::Goto(1),
                span: sp(12, 20),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(20, 24),
            },
        ],
    );
    let flow_res = check_flow(first_round_reject.clone());
    let (loop_res, is_first_round) =
        check_flow_in_loop_order_with_round(&first_round_reject, &[], &[(2, 1)]);
    assert_eq!(loop_res, flow_res);
    assert!(loop_res.is_err());
    assert!(is_first_round);

    // 回边拒绝：循环前已初始化，第一轮循环体 Move(0) 合法，回边后第二轮才冲突。
    let back_edge_reject = base(
        1,
        vec![],
        vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Goto(1),
                span: sp(0, 6),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(6, 12),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(14, 18),
                }],
                edge: Edge::Goto(1),
                span: sp(12, 20),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(20, 24),
            },
        ],
    );
    let flow_res = check_flow(back_edge_reject.clone());
    let (loop_res, is_first_round) =
        check_flow_in_loop_order_with_round(&back_edge_reject.clone(), &[], &[(2, 1)]);
    assert_eq!(loop_res, flow_res);
    assert!(loop_res.is_err());
    assert!(!is_first_round);

    // 将循环头 1 标记为 quiet 时，仅经回边造成的拒绝被静默（SPEC-0996）。
    assert_eq!(
        check_flow_in_loop_order_with_round(&back_edge_reject, &[1], &[(2, 1)]),
        (Ok(()), false)
    );
}
