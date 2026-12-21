//! `cleanup::verify` 篡改计划拒绝、`dag_flags` vs `flow_flags` 等价性与
//! `return_flags` 投影契约验证（SPEC-1133）。

use std::collections::BTreeSet;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, ResourceId, dag_flags, flow_flags, plan, return_flags, verify,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const S: Span = Span { start: 0, end: 8 };

fn lex_dag(locals: usize, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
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
fn verify_accepts_plan_and_rejects_every_kind_of_tampering() {
    let input = lex_dag(
        2,
        vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: S,
                },
                Statement {
                    op: Op::Init(1),
                    span: S,
                },
            ],
            edge: Edge::Return,
            span: S,
        }],
    );

    let checked = analyze(validate(input).expect("validate")).expect("analyze");
    let valid = plan(&checked).expect("plan");
    assert_eq!(verify(&checked, &valid), Ok(()));

    // 1. 缺少路径键
    let mut missing_path = valid.clone();
    missing_path.clear();
    assert!(verify(&checked, &missing_path).is_err());

    // 2. 多出路径键
    let mut extra_path = valid.clone();
    extra_path.insert(vec![0, 99], vec![]);
    assert!(verify(&checked, &extra_path).is_err());

    // 3. 动作逆序被篡改为声明序
    let mut reversed = valid.clone();
    reversed.get_mut(&vec![0]).unwrap().reverse();
    assert!(verify(&checked, &reversed).is_err());

    // 4. 缺少动作
    let mut missing_action = valid.clone();
    missing_action.get_mut(&vec![0]).unwrap().pop();
    assert!(verify(&checked, &missing_action).is_err());

    // 5. 多出动作
    let mut extra_action = valid.clone();
    extra_action.get_mut(&vec![0]).unwrap().push(Action {
        owner: 0,
        resource: ResourceId {
            block: 0,
            init_index: 0,
        },
    });
    assert!(verify(&checked, &extra_action).is_err());

    // 6. ResourceId 被篡改
    let mut wrong_id = valid.clone();
    wrong_id.get_mut(&vec![0]).unwrap()[0].resource.init_index = 99;
    assert!(verify(&checked, &wrong_id).is_err());
}

#[test]
fn dag_flags_and_flow_flags_agree_on_mixed_lexical_and_pure_move_dag() {
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 1,
                scoped: true,
                root: Root::Owned,
                mutable: true,
            },
        ],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::StorageLive(1),
                        span: S,
                    },
                ],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::Init(1),
                        span: S,
                    },
                    Statement {
                        op: Op::ReplaceFresh(0),
                        span: S,
                    },
                ],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: S,
                }],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::StorageDead(1),
                    span: S,
                }],
                edge: Edge::Return,
                span: S,
            },
        ],
    };

    let dag_plan = dag_flags(&input).expect("dag_flags should succeed");
    let flow_plan = flow_flags(&input).expect("flow_flags should succeed");
    assert_eq!(dag_plan, flow_plan);

    // 词法槽 0 与纯移动槽 1 都进入 flags，且 1 的释放只落在 immediate.storage_ends 中。
    assert_eq!(dag_plan.flags, BTreeSet::from([0, 1]));
    assert!(dag_plan.storage_ends.is_empty());
    assert!(dag_plan.immediate.storage_ends.contains_key(&(3, 0)));
    assert!(dag_plan.overwrites.contains_key(&(1, 1)));
}

#[test]
fn return_flags_matches_dag_flags_projection_on_non_scoped_dag() {
    let input = lex_dag(
        1,
        vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: S,
                }],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::ReplaceFresh(0),
                    span: S,
                }],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: S,
                }],
                edge: Edge::Goto(3),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    let dag_plan = dag_flags(&input).expect("dag_flags");
    let checked = analyze(validate(input).expect("validate")).expect("analyze");
    let ret_plan = return_flags(&checked).expect("return_flags");

    assert_eq!(ret_plan.returns, dag_plan.returns);
    assert_eq!(ret_plan.overwrites, dag_plan.overwrites);
    assert_eq!(ret_plan.flags, dag_plan.flags);
    assert_eq!(ret_plan.writes, dag_plan.writes);
    assert_eq!(ret_plan.flags, BTreeSet::from([0]));
}

#[test]
fn dag_flags_rejects_reachable_cycle_while_flow_flags_accepts_it() {
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![Local {
            ty: 0,
            scoped: true,
            root: Root::Owned,
            mutable: true,
        }],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::StorageLive(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::StorageDead(0),
                        span: S,
                    },
                ],
                edge: Edge::Goto(0),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    };

    assert!(matches!(
        dag_flags(&input),
        Err(Failure::Unsupported("reachable cycle"))
    ));
    let flow = flow_flags(&input).expect("flow_flags should accept cyclic scoped loop");
    assert!(flow.storage_ends.contains_key(&(1, 2)));
}
