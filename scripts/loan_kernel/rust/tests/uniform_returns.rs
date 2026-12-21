mod flow_flags;
mod return_flags;
mod return_resources;

use std::collections::BTreeMap;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::GuardedAction::{Always, IfOwned};
use lang_frontend_kernel::cleanup::{
    Action, GuardedAction, ResourceId, conditional_returns, plan, uniform_returns,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BlockId, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{Checked, analyze};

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
    analyze(validate(input_with_locals(blocks, locals)).unwrap()).unwrap()
}

fn input_with_locals(blocks: Vec<Block>, locals: usize) -> Input {
    Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true
            };
            locals
        ],
        callees: [Mode::Own, Mode::Inout]
            .map(|mode| vec![Parameter { ty: 0, mode }])
            .into(),
        entry: 0,
        blocks,
    }
}

fn call(callee: usize, local: usize) -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee,
        arguments: vec![Argument {
            local,
            span: SITE,
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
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

    // .lk 生成图含调用失败边。这里只对齐共同正常出口，owner 名称跨图稳定。
    let names = ["original", "unrelated"];
    let mut guards = vec!["guards"];
    for guarded in &conditional_returns(&graph).unwrap()[&3] {
        let (kind, action) = match guarded {
            Always(action) => ("always", action),
            IfOwned(action) => ("if_owned", action),
        };
        guards.extend([kind, names[action.owner]]);
    }
    let mut expected = vec![guards.join(" ")];
    for (label, arm) in [("consume", 1), ("retain", 2)] {
        let mut line = vec![label];
        for action in lang_frontend_kernel::cleanup::plan_path(&graph, &[0, arm, 3]).unwrap() {
            line.push(names[action.owner]);
        }
        expected.push(line.join(" "));
    }
    let generated = std::process::Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
        .env_remove("PYTHONOPTIMIZE")
        .args([
            "-B",
            "-m",
            "scripts.loan_kernel.rust.tests.generated_drop_oracle",
        ])
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    assert_eq!(
        String::from_utf8(generated.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        expected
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
        lang_frontend_kernel::cleanup::plan_path(&graph, &path),
        Ok(retained)
    );
}

type Slots = [Option<ResourceId>; 3];

// 每行直接列出该臂结束时的资源身份，独立于清理器和逐路径计划共用的语句重放。
fn arm_outcomes(block: BlockId) -> [(Vec<Op>, Slots); 8] {
    let first = Some(ResourceId {
        block: 0,
        init_index: 0,
    });
    let second = Some(ResourceId {
        block: 0,
        init_index: 1,
    });
    let replacement = Some(ResourceId {
        block,
        init_index: 1,
    });
    [
        (vec![], [first, second, None]),
        (vec![Op::Move(0)], [None, second, None]),
        (vec![Op::Move(1)], [first, None, None]),
        (vec![Op::Move(0), Op::Move(1)], [None, None, None]),
        (vec![Op::Move(0), Op::Init(0)], [replacement, second, None]),
        (vec![Op::Move(1), Op::Init(1)], [first, replacement, None]),
        (vec![Op::Transfer { from: 0, to: 2 }], [None, second, first]),
        (vec![Op::Transfer { from: 1, to: 2 }], [first, None, second]),
    ]
}

fn expected_join(arms: [&Slots; 3]) -> Option<Vec<GuardedAction>> {
    let mut actions = vec![];
    for owner in (0..3).rev() {
        let slots = arms.map(|row| row[owner]);
        let mut present = slots.into_iter().flatten();
        if let Some(resource) = present.next() {
            if present.any(|other| other != resource) {
                return None;
            }
            let action = Action { owner, resource };
            actions.push(if slots.contains(&None) {
                IfOwned(action)
            } else {
                Always(action)
            });
        }
    }
    Some(actions)
}

#[test]
fn three_predecessors_preserve_each_return_owners_initialization_identity() {
    let mut supported = 0;
    let mut ambiguous = 0;
    let [left, middle, right] = [3, 4, 5].map(arm_outcomes);
    for (a, end_a) in &left {
        for (b, end_b) in &middle {
            for (c, end_c) in &right {
                let graph = checked_with_locals(
                    vec![
                        block([Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
                        block([], Edge::Branch(3, 4)),
                        block([], Edge::Branch(5, 6)),
                        block(a.iter().cloned(), Edge::Goto(7)),
                        block(b.iter().cloned(), Edge::Goto(7)),
                        block(c.iter().cloned(), Edge::Goto(7)),
                        block([Op::Move(1)], Edge::Return),
                        block([], Edge::Return),
                    ],
                    3,
                );
                let expected = match expected_join([end_a, end_b, end_c]) {
                    Some(actions) => {
                        supported += 1;
                        Ok(BTreeMap::from([
                            (6, vec![Always(action(0, 0, 0))]),
                            (7, actions),
                        ]))
                    }
                    None => {
                        ambiguous += 1;
                        Err(Failure::Unsupported(
                            "return has multiple resource identities for an owner",
                        ))
                    }
                };
                assert_eq!(
                    conditional_returns(&graph),
                    expected,
                    "前驱 {a:?} / {b:?} / {c:?}"
                );
            }
        }
    }
    assert_eq!((supported, ambiguous), (240, 272));
}

#[test]
fn reinitialization_keeps_the_owner_but_changes_the_native_drop_identity() {
    use lang_frontend_kernel::cleanup::{Plan, plan_path, verify};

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
