//! `cleanup::trace::replay` 与 `cleanup::plan`/`cleanup::verify` 在替换赋值与混合调用下的契约测试（SPEC-1204）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, Plan, ResourceId, plan,
    trace::{Disposition, Event, Instance, replay, verify as verify_trace},
    verify as verify_plan,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const S: Span = Span { start: 0, end: 8 };
const ARG0: Span = Span { start: 1, end: 3 };
const ARG1: Span = Span { start: 4, end: 6 };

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

fn stmt(op: Op) -> Statement {
    Statement { op, span: S }
}

fn build_input(locals: usize, callees: Vec<Vec<Parameter>>, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 16,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            };
            locals
        ],
        callees,
        entry: 0,
        blocks,
    }
}

#[test]
fn replace_from_self_assign_preserves_resource_without_overwrite_while_cross_slot_overwrites() {
    let input = build_input(
        2,
        vec![],
        vec![Block {
            statements: vec![
                stmt(Op::Init(0)),
                stmt(Op::Init(1)),
                // 同槽自赋值：不得析构自身，原资源身份保持 (0, 0)。
                stmt(Op::ReplaceFrom {
                    source: arg(0, ARG1),
                    to: 0,
                }),
                // 跨槽替换：先析构槽 0 旧实例 (0, 0)，再安装槽 1 实例 (0, 1)。
                stmt(Op::ReplaceFrom {
                    source: arg(1, ARG1),
                    to: 0,
                }),
            ],
            edge: Edge::Return,
            span: S,
        }],
    );

    let events = replay(&input, &[0]).expect("replay should succeed");
    assert_eq!(verify_trace(&input, &[0], &events), Ok(()));
    assert_eq!(
        events,
        vec![
            Event {
                step: 0,
                statement: 3,
                owner: 0,
                instance: Instance {
                    site: ResourceId {
                        block: 0,
                        init_index: 0,
                    },
                    occurrence: 1,
                },
                disposition: Disposition::Overwrite,
            },
            Event {
                step: 0,
                statement: 4,
                owner: 0,
                instance: Instance {
                    site: ResourceId {
                        block: 0,
                        init_index: 1,
                    },
                    occurrence: 1,
                },
                disposition: Disposition::Return,
            },
        ]
    );

    let checked = analyze(validate(input).expect("valid DAG")).expect("ownership ok");
    let expected = Plan::from([(
        vec![0],
        vec![Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 1,
            },
        }],
    )]);
    assert_eq!(plan(&checked), Ok(expected.clone()));
    assert_eq!(verify_plan(&checked, &expected), Ok(()));

    // 篡改 ResourceId 为被覆盖的旧实例 (0, 0) 必须被 verify 拒绝。
    let stale = Plan::from([(
        vec![0],
        vec![Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        }],
    )]);
    assert!(matches!(
        verify_plan(&checked, &stale),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn mixed_shared_and_own_call_records_exact_own_argument_index_and_keeps_shared_live() {
    let input = build_input(
        2,
        vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
        ]],
        vec![Block {
            statements: vec![
                stmt(Op::Init(0)),
                stmt(Op::Init(1)),
                stmt(Op::CallUnit {
                    callee: 0,
                    arguments: vec![arg(0, ARG0), arg(1, ARG1)],
                    reserved_receiver: false,
                }),
            ],
            edge: Edge::Return,
            span: S,
        }],
    );

    let events = replay(&input, &[0]).expect("replay should succeed");
    assert_eq!(verify_trace(&input, &[0], &events), Ok(()));
    assert_eq!(
        events,
        vec![
            Event {
                step: 0,
                statement: 2,
                owner: 1,
                instance: Instance {
                    site: ResourceId {
                        block: 0,
                        init_index: 1,
                    },
                    occurrence: 1,
                },
                disposition: Disposition::Own { argument: 1 },
            },
            Event {
                step: 0,
                statement: 3,
                owner: 0,
                instance: Instance {
                    site: ResourceId {
                        block: 0,
                        init_index: 0,
                    },
                    occurrence: 1,
                },
                disposition: Disposition::Return,
            },
        ]
    );

    let checked = analyze(validate(input).expect("valid DAG")).expect("ownership ok");
    let expected = Plan::from([(
        vec![0],
        vec![Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        }],
    )]);
    assert_eq!(plan(&checked), Ok(expected.clone()));
    assert_eq!(verify_plan(&checked, &expected), Ok(()));
}

#[test]
fn replace_fresh_overwrites_live_slot_and_verify_rejects_duplicate_or_misordered_return() {
    let input = build_input(
        2,
        vec![],
        vec![Block {
            statements: vec![
                stmt(Op::Init(0)),
                stmt(Op::Init(1)),
                stmt(Op::ReplaceFresh(0)),
            ],
            edge: Edge::Return,
            span: S,
        }],
    );

    let events = replay(&input, &[0]).expect("replay should succeed");
    assert_eq!(verify_trace(&input, &[0], &events), Ok(()));
    assert_eq!(events[0].disposition, Disposition::Overwrite);
    assert_eq!(events[0].owner, 0);
    assert_eq!(events[0].instance.site.init_index, 0);
    assert_eq!(events[0].statement, 2);

    let checked = analyze(validate(input).expect("valid DAG")).expect("ownership ok");
    let a1 = Action {
        owner: 1,
        resource: ResourceId {
            block: 0,
            init_index: 1,
        },
    };
    let a0 = Action {
        owner: 0,
        resource: ResourceId {
            block: 0,
            init_index: 2,
        },
    };
    let expected = Plan::from([(vec![0], vec![a1, a0])]);
    assert_eq!(plan(&checked), Ok(expected.clone()));
    assert_eq!(verify_plan(&checked, &expected), Ok(()));

    // 逆序破坏、重复 owner 与多余路径均须被 verify 拒绝。
    for bad in [
        Plan::from([(vec![0], vec![a0, a1])]),
        Plan::from([(vec![0], vec![a1, a1])]),
        Plan::from([(vec![0], vec![a1, a0]), (vec![0, 0], vec![])]),
    ] {
        assert!(matches!(
            verify_plan(&checked, &bad),
            Err(Failure::Invalid(_))
        ));
    }
}
