//! 跨 graph::validate、ownership::analyze/check_flow 与 cleanup::return_resources 的错误优先级与混合类型契约测试。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{dag_flags, flow_flags};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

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

fn owned_mut(ty: usize, scoped: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable: true,
    }
}

#[test]
fn invalid_graph_and_unclosed_scoped_local_fail_before_ownership_rejections() {
    // 1. 越界跳转目标必须在所有入口都报 Invalid，先于任何后续 move 拒绝。
    let bad_edge = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![Statement {
                op: Op::Move(0),
                span: span(1, 2),
            }],
            edge: Edge::Goto(99),
            span: span(0, 5),
        }],
    };
    assert!(matches!(
        validate(bad_edge.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check_flow(bad_edge.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(dag_flags(&bad_edge), Err(Failure::Invalid(_))));
    assert!(matches!(flow_flags(&bad_edge), Err(Failure::Invalid(_))));

    // 2. 显式寿命槽 Return 时未关闭，即使已有可用性冲突也必须按存储合同报 Invalid。
    let unclosed_scoped = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_mut(0, true)],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::StorageLive(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::Init(0),
                    span: span(3, 4),
                },
            ],
            edge: Edge::Return,
            span: span(0, 10),
        }],
    };
    assert!(matches!(
        check_flow(unclosed_scoped.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        flow_flags(&unclosed_scoped),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn mixed_lexical_pure_move_and_copyable_types_agree_across_entry_points() {
    // types: 0 = LexicalResource, 1 = PureMoveOnly, 2 = Copyable
    // locals: 0 = lexical, 1 = pure_move, 2 = copyable
    // Copyable 交给 Own 形参是瞬时复制，不清空槽、不产生 return_resources 或 flags。
    let input = Input {
        source_len: 100,
        types: vec![
            TypeClass::LexicalResource,
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
        ],
        locals: vec![
            owned_mut(0, false),
            owned_mut(1, false),
            owned_mut(2, false),
        ],
        callees: vec![
            vec![Parameter {
                ty: 2,
                mode: Mode::Own,
            }],
            vec![Parameter {
                ty: 1,
                mode: Mode::Own,
            }],
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::Init(1),
                    span: span(3, 4),
                },
                Statement {
                    op: Op::Init(2),
                    span: span(5, 6),
                },
                // 连续两次把 Copyable 交给 Own 形参均合法。
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(2, 10, 12)],
                    },
                    span: span(10, 14),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(2, 16, 18)],
                    },
                    span: span(16, 20),
                },
                // PureMoveOnly 交给 Own 形参后在 Return 处无清理义务。
                Statement {
                    op: Op::CallUnit {
                        callee: 1,
                        reserved_receiver: false,
                        arguments: vec![arg(1, 22, 24)],
                    },
                    span: span(22, 26),
                },
            ],
            edge: Edge::Return,
            span: span(0, 40),
        }],
    };

    assert_eq!(check_flow(input.clone()), Ok(()));
    // validate/analyze 仅支持纯 LexicalResource 局部，混合 PureMoveOnly/Copyable 返回 Unsupported。
    assert!(matches!(
        validate(input.clone()),
        Err(Failure::Unsupported(_))
    ));

    assert!(matches!(dag_flags(&input), Err(Failure::Unsupported(_))));
    assert!(matches!(flow_flags(&input), Err(Failure::Unsupported(_))));

    // 仅含 LexicalResource + PureMoveOnly 时，dag_flags 与 flow_flags 均通过且完全一致。
    let non_copy = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        locals: vec![owned_mut(0, false), owned_mut(1, false)],
        callees: vec![vec![Parameter {
            ty: 1,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::Init(1),
                    span: span(3, 4),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![arg(1, 10, 12)],
                    },
                    span: span(10, 14),
                },
            ],
            edge: Edge::Return,
            span: span(0, 20),
        }],
    };
    let dag = dag_flags(&non_copy).unwrap();
    let flow = flow_flags(&non_copy).unwrap();
    assert_eq!(dag, flow);
    assert!(dag.flags.is_empty());
    assert!(dag.immediate.returns.is_empty());
    let exit_owners: Vec<_> = dag.returns[&0].iter().map(|s| s.owner).collect();
    assert_eq!(exit_owners, vec![0]);
}
