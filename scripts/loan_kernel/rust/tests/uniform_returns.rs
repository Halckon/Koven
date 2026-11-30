use std::collections::BTreeMap;

use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::{Action, ResourceId, plan, uniform_returns};
use koven_offline_kernel::graph::validate;
use koven_offline_kernel::input::{
    Argument, Block, BlockId, Edge, Input, Local, Mode, Op, Parameter, Span, Statement, TypeClass,
};
use koven_offline_kernel::ownership::{Checked, analyze};

const SITE: Span = Span { start: 0, end: 1 };
const OWN: usize = 0;
const INOUT: usize = 1;

fn block(ops: impl IntoIterator<Item = Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

fn checked(blocks: Vec<Block>) -> Checked {
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                mutable: true
            };
            2
        ],
        callees: [Mode::Own, Mode::Inout]
            .map(|mode| vec![Parameter { ty: 0, mode }])
            .into(),
        entry: 0,
        blocks,
    };
    analyze(validate(input).unwrap()).unwrap()
}

fn call(callee: usize, local: usize) -> Op {
    Op::CallUnit {
        callee,
        arguments: vec![Argument { local, span: SITE }],
    }
}

fn action(owner: usize, block: BlockId, init_index: usize) -> Action {
    Action {
        owner,
        resource: ResourceId { block, init_index },
    }
}

type Returns = BTreeMap<BlockId, Vec<Action>>;

// 小图使用逐路径计划分组，验证独立手写预期与查询结果。
fn check_small(graph: &Checked, expected: Option<Returns>) {
    let mut grouped = Returns::new();
    let uniform = plan(graph).unwrap().into_iter().all(|(path, actions)| {
        let exit = *path.last().unwrap();
        grouped.entry(exit).or_insert_with(|| actions.clone()) == &actions
    });
    assert_eq!(uniform.then_some(grouped), expected);
    match expected {
        Some(exits) => assert_eq!(uniform_returns(graph), Ok(exits)),
        None => assert!(matches!(
            uniform_returns(graph),
            Err(Failure::Unsupported(_))
        )),
    }
}

#[test]
fn different_exits_can_have_different_actions_and_unreachable_inout_is_irrelevant() {
    let graph = checked(vec![
        block([Op::Init(1), Op::Init(0)], Edge::Branch(1, 2)),
        block([], Edge::Return),
        block([Op::Move(1)], Edge::Return),
        block([Op::Init(0), call(INOUT, 0)], Edge::Return),
    ]);
    check_small(
        &graph,
        Some(Returns::from([
            (1, vec![action(1, 0, 0), action(0, 0, 1)]),
            (2, vec![action(0, 0, 1)]),
        ])),
    );
}

#[test]
fn divergent_resource_identity_survives_transfer_until_consumed() {
    for (after_transfer, expected_exit) in [
        (vec![], None),
        (vec![call(OWN, 1)], Some(vec![])),
        (vec![Op::Move(1), Op::Init(1)], Some(vec![action(1, 5, 2)])),
    ] {
        let mut ops = vec![Op::Transfer { from: 0, to: 1 }];
        ops.extend(after_transfer);
        let graph = checked(vec![
            block([], Edge::Branch(1, 2)),
            block([], Edge::Return),
            block([], Edge::Branch(3, 4)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([Op::Init(0)], Edge::Goto(5)),
            block(ops, Edge::Return),
        ]);
        check_small(
            &graph,
            expected_exit.map(|actions| Returns::from([(1, vec![]), (5, actions)])),
        );
    }
}

#[test]
fn presence_on_only_one_predecessor_is_divergent() {
    for branch in [Edge::Branch(1, 2), Edge::Branch(2, 1)] {
        let graph = checked(vec![
            block([], branch),
            block([Op::Init(1)], Edge::Goto(3)),
            block([], Edge::Goto(3)),
            block([], Edge::Return),
        ]);
        check_small(&graph, None);
    }
}

#[test]
fn opaque_inout_on_one_reachable_arm_blocks_the_summary() {
    let graph = checked(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([], Edge::Return),
        block([call(INOUT, 0)], Edge::Return),
    ]);
    assert!(matches!(
        uniform_returns(&graph),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn same_resource_survives_repeated_joins_beyond_the_eager_budget() {
    let mut blocks = vec![block([Op::Init(0)], Edge::Goto(1))];
    for _ in 0..11 {
        let id = blocks.len();
        blocks.push(block([], Edge::Branch(id + 1, id + 2)));
        blocks.push(block([], Edge::Goto(id + 3)));
        blocks.push(block([], Edge::Goto(id + 3)));
    }
    let end = blocks.len();
    blocks.push(block([], Edge::Return));
    let graph = checked(blocks);
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
    assert_eq!(
        uniform_returns(&graph),
        Ok(Returns::from([(end, vec![action(0, 0, 0)])]))
    );
}
