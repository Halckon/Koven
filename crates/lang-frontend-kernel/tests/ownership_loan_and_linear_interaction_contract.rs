//! 跨模块 loan、linear、prior_move 与 loop_order 交互契约测试。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, ElementIndex, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, check_flow_in_loop_order, check_flow_in_loop_order_with_round, common_prior_move,
    linear_diagnostics, unique_prior_move,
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

fn arg_with_name(local: usize, start: usize, end: usize, name_start: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: Some(span(name_start, name_start + 1)),
    }
}

fn field_arg(
    local: usize,
    start: usize,
    end: usize,
    field_span: Span,
    ty: usize,
    access: FieldAccess,
) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: Some(FieldPlace {
            field: Field {
                owner: 0,
                span: field_span,
                ty,
            },
            access,
        }),
        element: None,
        receiver: false,
        name: None,
    }
}

fn elem_arg(local: usize, start: usize, end: usize, index: ElementIndex) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: Some(index),
        receiver: false,
        name: None,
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

fn single_block_input(
    types: Vec<TypeClass>,
    locals: Vec<Local>,
    callees: Vec<Vec<Parameter>>,
    statements: Vec<Statement>,
) -> Input {
    Input {
        source_len: 400,
        types,
        locals,
        callees,
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0, 400),
        }],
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

fn owned_imm(ty: usize) -> Local {
    Local {
        ty,
        scoped: false,
        root: Root::Owned,
        mutable: false,
    }
}

#[test]
fn loan_place_overlap_matrix_and_earliest_conflict_in_same_call() {
    // types: 0 = LexicalResource
    // callees:
    //   0: (shared, inout)
    //   1: (shared, shared, inout)
    let types = vec![TypeClass::LexicalResource];
    let callees = vec![
        vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
        ],
        vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Inout,
            },
        ],
    ];

    // 不同字段之间分离：允许同调用内 shared(a.f1) 与 inout(a.f2)。
    let f1 = span(2, 3);
    let f2 = span(5, 6);
    let disjoint_fields = single_block_input(
        types.clone(),
        vec![owned_mut(0)],
        callees.clone(),
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(
                0,
                vec![
                    field_arg(0, 10, 12, f1, 0, FieldAccess::Inline),
                    field_arg(0, 14, 16, f2, 0, FieldAccess::Inline),
                ],
                span(10, 20),
            ),
        ],
    );
    assert_eq!(check_flow(disjoint_fields), Ok(()));

    // 不同已知元素之间分离：允许 shared(a[0]) 与 inout(a[1])。
    let disjoint_elems = single_block_input(
        types.clone(),
        vec![owned_mut(0)],
        callees.clone(),
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(
                0,
                vec![
                    elem_arg(0, 10, 12, ElementIndex::Known(0)),
                    elem_arg(0, 14, 16, ElementIndex::Known(1)),
                ],
                span(10, 20),
            ),
        ],
    );
    assert_eq!(check_flow(disjoint_elems), Ok(()));

    // 字段与元素永不分离：即使都是已知位置，也报 LOAN_CONFLICT 且指向首个重叠借用。
    let field_vs_elem = single_block_input(
        types.clone(),
        vec![owned_mut(0)],
        callees.clone(),
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(
                0,
                vec![
                    field_arg(0, 10, 12, f1, 0, FieldAccess::Inline),
                    elem_arg(0, 14, 16, ElementIndex::Known(0)),
                ],
                span(10, 20),
            ),
        ],
    );
    assert_eq!(
        check_flow(field_vs_elem),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(14, 16),
            conflict: Some(span(10, 12)),
        })
    );

    // 多个重叠 shared 借用后跟 inout：conflict 指向最早的重叠借用 (10..12)。
    let earliest_overlap = single_block_input(
        types,
        vec![owned_mut(0)],
        callees,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(
                1,
                vec![
                    elem_arg(0, 10, 12, ElementIndex::Known(0)),
                    arg(0, 14, 16),
                    elem_arg(0, 18, 20, ElementIndex::Unknown),
                ],
                span(10, 22),
            ),
        ],
    );
    let diags = linear_diagnostics(&earliest_overlap).unwrap();
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "LOAN_CONFLICT");
    assert_eq!(diags[0].span, span(18, 20));
    assert_eq!(diags[0].conflict, Some(span(10, 12)));
}

#[test]
fn linear_diagnostics_marked_unavailable_precedes_immutable_and_tracks_prior_move() {
    // callee 0: (own), callee 1: (inout), callee 2: (shared)
    let types = vec![TypeClass::LexicalResource];
    let callees = vec![
        vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }],
        vec![Parameter {
            ty: 0,
            mode: Mode::Inout,
        }],
        vec![Parameter {
            ty: 0,
            mode: Mode::Shared,
        }],
    ];

    // 不可变根先被 move，随后带 `&` 传给 inout：报 LOAN_UNAVAILABLE 在名称处，并带 prior_move。
    // 同时再追加一次 shared 读取，linear_diagnostics 应记录两条不可用错误，
    // common_prior_move 因并非全是 MOVE_UNAVAILABLE 而返回 None。
    let input = single_block_input(
        types.clone(),
        vec![owned_imm(0)],
        callees.clone(),
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(0, vec![arg(0, 10, 14)], span(10, 15)),
            call_stmt(1, vec![arg_with_name(0, 20, 26, 21)], span(20, 27)),
            call_stmt(2, vec![arg(0, 30, 34)], span(30, 35)),
        ],
    );
    let diags = linear_diagnostics(&input).unwrap();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].code, "LOAN_UNAVAILABLE");
    assert_eq!(diags[0].span, span(21, 22));
    assert_eq!(diags[0].prior_move, Some(span(10, 14)));
    assert_eq!(diags[1].code, "LOAN_UNAVAILABLE");
    assert_eq!(diags[1].span, span(30, 34));
    assert_eq!(diags[1].prior_move, Some(span(10, 14)));
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(common_prior_move(&input), Ok(None));

    // 当全部后续拒绝都是同一根的 MOVE_UNAVAILABLE 且来自同一先前 move 时，
    // common_prior_move 返回该 move 的 span，而 unique_prior_move 仍返回 None。
    let multi_move = single_block_input(
        types,
        vec![owned_mut(0)],
        callees,
        vec![
            Statement {
                op: Op::Init(0),
                span: span(1, 2),
            },
            call_stmt(0, vec![arg(0, 10, 14)], span(10, 15)),
            call_stmt(0, vec![arg(0, 20, 24)], span(20, 25)),
            call_stmt(0, vec![arg(0, 30, 34)], span(30, 35)),
        ],
    );
    assert_eq!(unique_prior_move(&multi_move), Ok(None));
    assert_eq!(common_prior_move(&multi_move), Ok(Some(span(10, 14))));
}

#[test]
fn write_error_root_and_field_access_matrix_via_check_flow() {
    let types = vec![TypeClass::LexicalResource];
    let callees = vec![vec![Parameter {
        ty: 0,
        mode: Mode::Inout,
    }]];
    let f = span(2, 3);

    let cases = [
        // (root, mutable, field_access_opt, is_element, is_receiver, expected_code_opt)
        (
            Root::Owned,
            false,
            None,
            false,
            false,
            Some("LOAN_IMMUTABLE"),
        ),
        (Root::Owned, false, None, false, true, None),
        (Root::Owned, false, None, true, false, None),
        (
            Root::Owned,
            false,
            Some(FieldAccess::Inline),
            false,
            false,
            Some("LOAN_IMMUTABLE"),
        ),
        (
            Root::Owned,
            false,
            Some(FieldAccess::Payload),
            false,
            false,
            None,
        ),
        (
            Root::Owned,
            true,
            Some(FieldAccess::ReadOnly),
            false,
            false,
            Some("LOAN_IMMUTABLE"),
        ),
        (
            Root::Shared,
            false,
            Some(FieldAccess::Payload),
            false,
            false,
            Some("LOAN_IMMUTABLE"),
        ),
        (
            Root::Captured,
            true,
            Some(FieldAccess::Payload),
            false,
            false,
            Some("IMMUTABLE_CAPTURE"),
        ),
        (
            Root::Captured,
            false,
            Some(FieldAccess::Inline),
            false,
            false,
            Some("LOAN_IMMUTABLE"),
        ),
        (
            Root::Exclusive,
            true,
            Some(FieldAccess::Inline),
            false,
            false,
            None,
        ),
    ];

    for (root, mutable, access, is_element, is_receiver, expected) in cases {
        let argument = Argument {
            local: 0,
            span: span(10, 14),
            field: access.map(|access| FieldPlace {
                field: Field {
                    owner: 0,
                    span: f,
                    ty: 0,
                },
                access,
            }),
            element: is_element.then_some(ElementIndex::Known(0)),
            receiver: is_receiver,
            name: None,
        };
        let input = single_block_input(
            types.clone(),
            vec![Local {
                ty: 0,
                scoped: false,
                root,
                mutable,
            }],
            callees.clone(),
            vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                call_stmt(0, vec![argument], span(10, 16)),
            ],
        );
        match expected {
            None => assert_eq!(
                check_flow(input),
                Ok(()),
                "case ({root:?}, mut={mutable}, access={access:?}, elem={is_element}, recv={is_receiver})"
            ),
            Some(code) => assert_eq!(
                check_flow(input),
                Err(Failure::Reject {
                    code,
                    local: 0,
                    span: span(10, 14),
                    conflict: None,
                }),
                "case ({root:?}, mut={mutable}, access={access:?}, elem={is_element}, recv={is_receiver})"
            ),
        }
    }
}

#[test]
fn multi_backedge_loop_order_skips_reinitialized_move_and_tracks_round_flag() {
    // Block 0: init(0) -> Goto(1)
    // Block 1 (header): Branch(2, 5)
    // Block 2 (body): read(0) -> Branch(3, 4)
    // Block 3 (continue 1): move(0)@40, init(0)@50 -> Goto(1)  (reinitialized!)
    // Block 4 (continue 2): move(0)@60 -> Goto(1)              (not reinitialized!)
    // Block 5 (exit): Return
    let input = Input {
        source_len: 200,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0)],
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
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                }],
                edge: Edge::Goto(1),
                span: span(0, 5),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 5),
                span: span(10, 11),
            },
            Block {
                statements: vec![call_stmt(0, vec![arg(0, 20, 24)], span(20, 25))],
                edge: Edge::Branch(3, 4),
                span: span(20, 26),
            },
            Block {
                statements: vec![
                    call_stmt(1, vec![arg(0, 40, 44)], span(40, 45)),
                    Statement {
                        op: Op::Init(0),
                        span: span(50, 52),
                    },
                ],
                edge: Edge::Goto(1),
                span: span(40, 55),
            },
            Block {
                statements: vec![call_stmt(1, vec![arg(0, 60, 64)], span(60, 65))],
                edge: Edge::Goto(1),
                span: span(60, 66),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: span(80, 81),
            },
        ],
    };

    let (verdict, first_round) = check_flow_in_loop_order_with_round(&input, &[], &[]);
    assert!(!first_round);
    assert_eq!(
        verdict,
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(60, 64),
            conflict: None,
        })
    );
    // 静音循环头 1 后，只由回边造成的拒绝不再上报。
    assert_eq!(check_flow_in_loop_order(&input, &[1], &[]), Ok(()));
    // 同一回边下 block 2/3/4 会同时产生多个不可用报告，unique_prior_move 应返回 None。
    assert_eq!(unique_prior_move(&input), Ok(None));
}
