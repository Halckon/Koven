//! `ownership::flow_diagnostics` 多块多错误契约测试：覆盖分支合流、循环回边、多移动源歧义消解
//! 与借用根初始化转移不级联空槽误报。
use lang_frontend_kernel::{
    Failure,
    input::{
        Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter,
        Root, Span, Statement, TypeClass,
    },
    ownership::{flow_diagnostics, flow_diagnostics_with_quiet, linear_flow_diagnostics},
};

const fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: sp(start, end),
    }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: sp(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn flow_diagnostics_reports_unique_prior_move_across_conditional_branch() {
    // b0: Init(0); Branch(1, 2)
    // b1: Move(0) @ 10..12; Goto(2)
    // b2: Move(0) @ 20..22; Return
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 10, 12)],
                edge: Edge::Goto(2),
                span: sp(10, 14),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 20, 22)],
                edge: Edge::Return,
                span: sp(20, 24),
            },
        ],
    };

    assert!(matches!(
        linear_flow_diagnostics(&input),
        Err(Failure::Unsupported(
            "linear diagnostics require one returning block"
        ))
    ));

    let errors = flow_diagnostics(&input).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[0].span, sp(20, 22));
    assert_eq!(errors[0].prior_move, Some(sp(10, 12)));
}

#[test]
fn flow_diagnostics_reports_loop_backedge_and_post_loop_use_with_same_prior_move() {
    // b0: Init(0); Goto(1)
    // b1 (header): Branch(2, 3)
    // b2 (body): CallUnit(own 0) @ 10..15; Goto(1)
    // b3 (exit): CallUnit(own 0) @ 20..25; Return
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Goto(1),
                span: sp(0, 4),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(5, 8),
            },
            Block {
                statements: vec![stmt(
                    Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 10, 15)],
                    },
                    10,
                    15,
                )],
                edge: Edge::Goto(1),
                span: sp(10, 16),
            },
            Block {
                statements: vec![stmt(
                    Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(0, 20, 25)],
                    },
                    20,
                    25,
                )],
                edge: Edge::Return,
                span: sp(20, 26),
            },
        ],
    };

    let errors = flow_diagnostics(&input).unwrap();
    assert_eq!(errors.len(), 2);
    assert_eq!(errors[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[0].span, sp(10, 15));
    assert_eq!(errors[0].prior_move, Some(sp(10, 15)));
    assert_eq!(errors[1].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[1].span, sp(20, 25));
    assert_eq!(errors[1].prior_move, Some(sp(10, 15)));
}

#[test]
fn flow_diagnostics_clears_prior_move_when_two_distinct_branches_move_local() {
    // b0: Init(0); Branch(1, 2)
    // b1: Move(0) @ 10..12; Goto(3)
    // b2: Move(0) @ 14..16; Goto(3)
    // b3: Move(0) @ 20..22; Return
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Branch(1, 2),
                span: sp(0, 4),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 10, 12)],
                edge: Edge::Goto(3),
                span: sp(10, 12),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 14, 16)],
                edge: Edge::Goto(3),
                span: sp(14, 16),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 20, 22)],
                edge: Edge::Return,
                span: sp(20, 22),
            },
        ],
    };

    let errors = flow_diagnostics(&input).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[0].span, sp(20, 22));
    assert_eq!(errors[0].prior_move, None);
}

#[test]
fn flow_diagnostics_does_not_cascade_unavailable_after_borrowed_transfer_init() {
    // 0: Borrow param (Root::Shared), 1: Owned var cur
    // b0: Init(0); Transfer { from: 0, to: 1 } @ 10..14 -> MOVE_BORROWED; Goto(1)
    // b1: MoveComponent(cur.next) @ 20..28 -> MOVE_COMPONENT (not MOVE_UNAVAILABLE); Return
    let mut comp = arg(1, 20, 28);
    comp.field = Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: sp(1, 5),
        },
        access: FieldAccess::Inline,
    });
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Shared,
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    stmt(Op::Init(0), 0, 2),
                    stmt(Op::Transfer { from: 0, to: 1 }, 10, 14),
                ],
                edge: Edge::Goto(1),
                span: sp(0, 16),
            },
            Block {
                statements: vec![stmt(
                    Op::MoveComponent {
                        place: comp,
                        tail: Box::new([]),
                        element: false,
                    },
                    20,
                    28,
                )],
                edge: Edge::Return,
                span: sp(20, 30),
            },
        ],
    };

    let errors = flow_diagnostics(&input).unwrap();
    assert_eq!(errors.len(), 2);
    assert_eq!(errors[0].code, "MOVE_BORROWED");
    assert_eq!(errors[0].span, sp(10, 14));
    assert_eq!(errors[1].code, "MOVE_COMPONENT");
    assert_eq!(errors[1].span, sp(20, 28));
}

#[test]
fn flow_diagnostics_with_quiet_suppresses_muted_loop_backedge_rejection() {
    // b0: Init(0); Goto(1)
    // b1 (header): Branch(2, 3)
    // b2 (body): Move(0) @ 10..12; Goto(1)
    // b3 (exit): Return
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Goto(1),
                span: sp(0, 4),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(5, 8),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 10, 12)],
                edge: Edge::Goto(1),
                span: sp(10, 14),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(16, 18),
            },
        ],
    };

    // 未静音时循环回边报 MOVE_UNAVAILABLE；静音循环头 1 后仅首轮检查，无外层拒绝。
    let unmuted = flow_diagnostics(&input).unwrap();
    assert_eq!(unmuted.len(), 1);
    assert_eq!(unmuted[0].code, "MOVE_UNAVAILABLE");
    let muted = flow_diagnostics_with_quiet(&input, &[1]).unwrap();
    assert!(muted.is_empty());
}

#[test]
fn flow_diagnostics_dedups_loop_interior_early_return_and_duplicate_backedge_moves() {
    // b0: Init(0); Goto(1)
    // b1 (header): Branch(2, 5)
    // b2 (when dispatch): Branch(3, 4)
    // b3 (early-return arm): Move(0) @ 10..12; Return
    // b4 (repeating arm): Move(0) @ 20..22; Goto(1)
    // b5 (post-loop exit): Move(0) @ 30..32; Return
    let input = Input {
        source_len: 40,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Goto(1),
                span: sp(0, 4),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 5),
                span: sp(5, 8),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(3, 4),
                span: sp(8, 9),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 10, 12)],
                edge: Edge::Return,
                span: sp(10, 14),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 20, 22)],
                edge: Edge::Goto(1),
                span: sp(20, 24),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 30, 32)],
                edge: Edge::Return,
                span: sp(30, 34),
            },
        ],
    };

    let errors = flow_diagnostics(&input).unwrap();
    // 循环内部仅保留重复边移动点 20..22（过滤提前返回臂 10..12 的回边连锁误报），同时保留循环外 30..32。
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[0].span, sp(20, 22));
    assert_eq!(errors[0].prior_move, Some(sp(20, 22)));
    assert_eq!(errors[1].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[1].span, sp(30, 32));
    assert_eq!(errors[1].prior_move, Some(sp(20, 22)));
}

#[test]
fn flow_diagnostics_suppresses_loop_backedge_rejection_when_body_has_forward_error() {
    // b0: Init(0); Goto(1)
    // b1 (header): Branch(2, 3)
    // b2 (body): Move(0) @ 10..12; Move(0) @ 14..16 (首轮前向错误); Goto(1)
    // b3 (exit): Return
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![stmt(Op::Init(0), 0, 2)],
                edge: Edge::Goto(1),
                span: sp(0, 4),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(5, 8),
            },
            Block {
                statements: vec![stmt(Op::Move(0), 10, 12), stmt(Op::Move(0), 14, 16)],
                edge: Edge::Goto(1),
                span: sp(10, 18),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(20, 22),
            },
        ],
    };

    let errors = flow_diagnostics(&input).unwrap();
    // 循环体首轮前向已有 14..16 错误，因此不再额外附加回边诱发的 10..12 错误。
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, "MOVE_UNAVAILABLE");
    assert_eq!(errors[0].span, sp(14, 16));
    assert_eq!(errors[0].prior_move, Some(sp(10, 12)));
}
