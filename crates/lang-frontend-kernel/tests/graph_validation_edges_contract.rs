//! SPEC-1185：`graph::validate`、`Edge::successors` 与结构/能力边界契约测试。
//! 覆盖重复分支边去重、不可达块非法引用优先于可达环、根能力与可变性/寿命互斥、
//! `BindOwn` 紧邻 `StorageLive` 约束以及 `CallUnit::reserved_receiver` 结构守卫。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};

const SPAN: Span = Span { start: 1, end: 5 };

fn local(ty: usize, mutable: bool, scoped: bool, root: Root) -> Local {
    Local {
        ty,
        mutable,
        scoped,
        root,
    }
}

fn block(statements: Vec<Statement>, edge: Edge) -> Block {
    Block {
        statements,
        edge,
        span: SPAN,
    }
}

fn stmt(op: Op) -> Statement {
    Statement { op, span: SPAN }
}

fn base_input(locals: Vec<Local>, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 16,
        types: vec![TypeClass::LexicalResource],
        locals,
        callees: Vec::new(),
        entry: 0,
        blocks,
    }
}

#[test]
fn edge_successors_dedupes_identical_branch_targets_and_orders_distinct_ones() {
    assert_eq!(Edge::Return.successors().collect::<Vec<_>>(), vec![]);
    assert_eq!(Edge::Goto(3).successors().collect::<Vec<_>>(), vec![3]);
    assert_eq!(
        Edge::Branch(2, 2).successors().collect::<Vec<_>>(),
        vec![2]
    );
    assert_eq!(
        Edge::Branch(2, 4).successors().collect::<Vec<_>>(),
        vec![2, 4]
    );
}

#[test]
fn root_capability_invariants_reject_mismatched_mutability_or_scoping() {
    let invalid_locals = [
        local(0, false, false, Root::Exclusive),
        local(0, true, true, Root::Exclusive),
        local(0, true, false, Root::Shared),
        local(0, false, true, Root::Shared),
        local(0, false, true, Root::Captured),
        local(0, true, true, Root::Captured),
    ];
    for bad in invalid_locals {
        let input = base_input(vec![bad], vec![block(vec![], Edge::Return)]);
        assert!(matches!(validate(input), Err(Failure::Invalid(_))));
    }

    // 合法组合均应通过结构校验。
    let valid_locals = [
        local(0, false, false, Root::Owned),
        local(0, true, false, Root::Owned),
        local(0, true, false, Root::Exclusive),
        local(0, false, false, Root::Shared),
        local(0, false, false, Root::Captured),
        local(0, true, false, Root::Captured),
    ];
    for ok in valid_locals {
        let input = base_input(vec![ok], vec![block(vec![], Edge::Return)]);
        // 非 Owned 根在 DAG 返回清理入口会被报 Unsupported，而非 Invalid。
        let res = validate(input);
        assert!(!matches!(res, Err(Failure::Invalid(_))));
    }
}

#[test]
fn bind_own_requires_immediate_preceding_storage_live_for_immutable_scoped_target() {
    let locals = vec![
        local(0, false, false, Root::Owned),
        local(0, false, true, Root::Owned),
    ];
    // 中间插入 Init(0) 打破紧邻约束 -> Invalid。
    let broken = base_input(
        locals.clone(),
        vec![block(
            vec![
                stmt(Op::StorageLive(1)),
                stmt(Op::Init(0)),
                stmt(Op::BindOwn { from: 0, to: 1 }),
            ],
            Edge::Return,
        )],
    );
    assert!(matches!(validate(broken), Err(Failure::Invalid(_))));

    // 目标为可变槽 -> Invalid。
    let mutable_target = base_input(
        vec![
            local(0, false, false, Root::Owned),
            local(0, true, true, Root::Owned),
        ],
        vec![block(
            vec![
                stmt(Op::StorageLive(1)),
                stmt(Op::BindOwn { from: 0, to: 1 }),
            ],
            Edge::Return,
        )],
    );
    assert!(matches!(validate(mutable_target), Err(Failure::Invalid(_))));
}

#[test]
fn reserved_receiver_requires_whole_first_inout_argument() {
    let mut input = base_input(
        vec![local(0, true, false, Root::Owned)],
        vec![block(
            vec![stmt(Op::CallUnit {
                callee: 0,
                arguments: vec![Argument {
                    local: 0,
                    span: SPAN,
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                }],
                reserved_receiver: true,
            })],
            Edge::Return,
        )],
    );
    // 形参为 Shared 时，reserved_receiver 必须被判为 Invalid。
    input.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Shared,
    }]);
    assert!(matches!(validate(input.clone()), Err(Failure::Invalid(_))));

    // 改为 Inout 后结构合法，但 DAG 返回清理入口报告 Unsupported。
    input.callees[0][0].mode = Mode::Inout;
    assert!(matches!(validate(input), Err(Failure::Unsupported(_))));
}

#[test]
fn unreachable_invalid_edge_takes_precedence_over_reachable_cycle() {
    let input = base_input(
        vec![local(0, true, false, Root::Owned)],
        vec![block(vec![], Edge::Goto(0)), block(vec![], Edge::Goto(9))],
    );
    assert!(matches!(validate(input), Err(Failure::Invalid(_))));
}
