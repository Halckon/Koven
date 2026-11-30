use std::collections::BTreeMap;

use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::GuardedAction::{Always, IfOwned};
use koven_offline_kernel::cleanup::{
    Action, GuardedAction, ResourceId, conditional_returns, plan, uniform_returns,
};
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
    checked_with_locals(blocks, 2)
}

fn checked_with_locals(blocks: Vec<Block>, locals: usize) -> Checked {
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: true
            };
            locals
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

fn check_guarded(graph: &Checked, expected: BTreeMap<BlockId, Vec<GuardedAction>>) {
    let summary = conditional_returns(graph).unwrap();
    assert_eq!(summary, expected);
    for (path, actions) in plan(graph).unwrap() {
        let concrete: Vec<_> = summary[path.last().unwrap()]
            .iter()
            .filter_map(|guarded| match guarded {
                Always(action) => Some(*action),
                IfOwned(action) => actions
                    .iter()
                    .any(|a| a.owner == action.owner)
                    .then_some(*action),
            })
            .collect();
        assert_eq!(concrete, actions, "路径 {path:?}");
    }
}

#[test]
fn conditional_consume_keeps_unrelated_cleanup_on_both_arms() {
    let graph = checked(vec![
        block([Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
        block([call(OWN, 0)], Edge::Goto(3)),
        block([], Edge::Goto(3)),
        block([], Edge::Return),
    ]);
    check_guarded(
        &graph,
        BTreeMap::from([(3, vec![Always(action(1, 0, 1)), IfOwned(action(0, 0, 0))])]),
    );
}

#[test]
fn transferring_on_one_arm_guards_each_current_owner_of_the_same_resource() {
    let graph = checked(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([Op::Transfer { from: 0, to: 1 }], Edge::Goto(3)),
        block([], Edge::Goto(3)),
        block([], Edge::Return),
    ]);
    check_guarded(
        &graph,
        BTreeMap::from([(3, vec![IfOwned(action(1, 0, 0)), IfOwned(action(0, 0, 0))])]),
    );
}

// 小图使用逐路径计划分组，验证独立手写预期与查询结果。
fn check_small(graph: &Checked, expected: Option<Returns>) {
    let mut grouped = Returns::new();
    let uniform = plan(graph).unwrap().into_iter().all(|(path, actions)| {
        let exit = *path.last().unwrap();
        grouped.entry(exit).or_insert_with(|| actions.clone()) == &actions
    });
    assert_eq!(uniform.then_some(grouped), expected);
    match expected {
        Some(exits) => {
            assert_eq!(uniform_returns(graph).unwrap(), exits);
            let guarded = exits
                .into_iter()
                .map(|(exit, actions)| (exit, actions.into_iter().map(Always).collect()))
                .collect();
            check_guarded(graph, guarded);
        }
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
        if expected_exit.is_none() {
            assert!(matches!(
                conditional_returns(&graph),
                Err(Failure::Unsupported(_))
            ));
        }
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
        check_guarded(
            &graph,
            BTreeMap::from([(3, vec![IfOwned(action(1, 1, 0))])]),
        );
    }
}

#[test]
fn empty_predecessor_cannot_mask_two_different_initializers() {
    for arm in [1, 3, 4] {
        let mut blocks = vec![
            block([], Edge::Branch(1, 2)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([], Edge::Branch(3, 4)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([], Edge::Return),
        ];
        blocks[arm] = block([], Edge::Goto(5));
        let graph = checked(blocks);
        assert!(
            matches!(conditional_returns(&graph), Err(Failure::Unsupported(_))),
            "空分支 {arm}"
        );
    }
}

#[test]
fn uniform_summary_reports_its_first_failure_even_with_a_later_opaque_call() {
    let opaque = Failure::Unsupported("opaque inout may replace a resource");
    let divergent = Failure::Unsupported("return cleanup depends on the path");
    // 可达拓扑序先访问入口的右臂；交换分支，分别让两个失败出口先出现。
    for (branch, first) in [
        (Edge::Branch(1, 2), divergent),
        (Edge::Branch(2, 1), opaque.clone()),
    ] {
        let graph = checked(vec![
            block([Op::Init(0)], branch),
            block([call(INOUT, 0)], Edge::Return),
            block([], Edge::Branch(3, 4)),
            block([Op::Move(0)], Edge::Goto(5)),
            block([], Edge::Goto(5)),
            block([], Edge::Return),
        ]);
        assert_eq!(uniform_returns(&graph), Err(first));
        assert_eq!(conditional_returns(&graph), Err(opaque.clone()));
    }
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
    let graph = checked(blocks.clone());
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
    assert_eq!(
        uniform_returns(&graph),
        Ok(Returns::from([(end, vec![action(0, 0, 0)])]))
    );
    blocks[2] = block([Op::Init(1)], Edge::Goto(4));
    let conditional = checked(blocks);
    assert_eq!(
        plan(&conditional),
        Err(Failure::Unsupported(
            "cleanup exceeds the 4096 reachable path-prefix budget"
        ))
    );
    assert_eq!(
        conditional_returns(&conditional),
        Ok(BTreeMap::from([(
            end,
            vec![IfOwned(action(1, 2, 0)), Always(action(0, 0, 0))]
        )]))
    );
}

#[test]
fn thirty_independent_conditional_owners_share_one_return_summary() {
    const OWNERS: usize = 30;
    let mut blocks = Vec::new();
    for owner in 0..OWNERS {
        let id = blocks.len();
        blocks.push(block([Op::Init(owner)], Edge::Branch(id + 1, id + 2)));
        blocks.push(block([Op::Move(owner)], Edge::Goto(id + 3)));
        blocks.push(block([], Edge::Goto(id + 3)));
    }
    let exit = blocks.len();
    blocks.push(block([], Edge::Return));
    let graph = checked_with_locals(blocks, OWNERS);

    let expected: Vec<_> = (0..OWNERS)
        .rev()
        .map(|i| IfOwned(action(i, 3 * i, 0)))
        .collect();
    assert_eq!(
        conditional_returns(&graph),
        Ok(BTreeMap::from([(exit, expected)]))
    );
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));

    // 固定一条奇数槽被移走的真实路径，具体清理顺序应与摘要按占用筛选后的顺序相同。
    let mut path = Vec::new();
    for i in 0..OWNERS {
        let arm = if i % 2 == 0 { 2 } else { 1 };
        path.extend([3 * i, 3 * i + arm]);
    }
    path.push(exit);
    let retained: Vec<_> = (0..OWNERS)
        .rev()
        .filter(|i| i % 2 == 0)
        .map(|i| action(i, 3 * i, 0))
        .collect();
    assert_eq!(
        koven_offline_kernel::cleanup::plan_path(&graph, &path),
        Ok(retained)
    );
}

#[test]
fn reinitialization_keeps_the_owner_but_changes_the_native_drop_identity() {
    use koven_offline_kernel::cleanup::{Plan, plan_path, verify};

    let graph = checked(vec![
        block([Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
        block([call(OWN, 0), Op::Init(0)], Edge::Goto(3)),
        block([], Edge::Goto(3)),
        block([], Edge::Return),
    ]);
    assert_eq!(
        conditional_returns(&graph),
        Err(Failure::Unsupported(
            "return has multiple resource identities for an owner"
        ))
    );

    let moved = vec![0, 1, 3];
    let retained = vec![0, 2, 3];
    let after_move = plan_path(&graph, &moved).unwrap();
    let after_retain = plan_path(&graph, &retained).unwrap();
    // consume 的形参在 join 之前析构。只有两个 join 后的序列来自当前函数的出口。
    let native = include_str!("../../differential_cases/cleanup-reinitialized-after-join.stdout");
    let (left, right) = native
        .strip_prefix("moved\nconsume\noriginal\njoin\n")
        .unwrap()
        .split_once("retained\njoin\n")
        .unwrap();
    for (actions, output) in [(&after_move, left), (&after_retain, right)] {
        let names: Vec<_> = actions
            .iter()
            .map(
                |a| match (a.owner, a.resource.block, a.resource.init_index) {
                    (0, 0, 0) => "original",
                    (1, 0, 1) => "unrelated",
                    (0, 1, 1) => "replacement",
                    _ => panic!("unexpected cleanup action {a:?}"),
                },
            )
            .collect();
        assert_eq!(names, output.lines().collect::<Vec<_>>());
    }

    let valid = Plan::from([
        (moved.clone(), after_move.clone()),
        (retained.clone(), after_retain.clone()),
    ]);
    assert_eq!(verify(&graph, &valid), Ok(()));
    // 两份候选只有槽 0 的 Init 身份不同，交换后 owner、次数与逆序仍相同。
    let swapped = Plan::from([(moved, after_retain), (retained, after_move)]);
    assert_eq!(
        verify(&graph, &swapped),
        Err(Failure::Invalid("incorrect resource or owner at return"))
    );
}
