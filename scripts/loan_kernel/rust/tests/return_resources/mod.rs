use super::{INOUT, OWN, action, block, call, checked};
use std::collections::{BTreeMap, BTreeSet};

use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::{
    Action, OwnerResources, ResourceId, plan, plan_path, return_resources,
};
use koven_offline_kernel::input::{BlockId, Edge, LocalId, Op};
use koven_offline_kernel::ownership::Checked;

pub(super) fn resources(
    owner: LocalId,
    always_owned: bool,
    sites: &[(BlockId, usize)],
) -> OwnerResources {
    OwnerResources {
        owner,
        always_owned,
        origins: sites
            .iter()
            .map(|&(block, init_index)| ResourceId { block, init_index })
            .collect(),
    }
}

// 按具体出口和当前槽分组，以逐路径动作独立计算持有频率和精确来源集合。
fn check_small(graph: &Checked, expected: BTreeMap<BlockId, Vec<OwnerResources>>) {
    let mut exits = BTreeMap::<BlockId, Vec<Vec<Action>>>::new();
    for (path, actions) in plan(graph).unwrap() {
        exits
            .entry(*path.last().unwrap())
            .or_default()
            .push(actions);
    }
    let enumerated = exits
        .into_iter()
        .map(|(exit, paths)| {
            let mut summary = Vec::new();
            for owner in (0..graph.graph().input().locals.len()).rev() {
                let mut origins = BTreeSet::new();
                let mut owned = 0;
                for actions in &paths {
                    if let Some(action) = actions.iter().find(|a| a.owner == owner) {
                        origins.insert(action.resource);
                        owned += 1;
                    }
                }
                if owned > 0 {
                    summary.push(OwnerResources {
                        owner,
                        always_owned: owned == paths.len(),
                        origins,
                    });
                }
            }
            (exit, summary)
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(enumerated, expected);
    assert_eq!(return_resources(graph), Ok(expected));
}

#[test]
fn merging_overlapping_origins_keeps_both_sibling_exits_independent() {
    // 两臂分别持有 A/B 和 B/C。只有共同出口可以看到全部三个来源。
    let graph = checked(vec![
        block([], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(4)),
        block([], Edge::Branch(3, 5)),
        block([Op::Init(0)], Edge::Branch(4, 6)),
        block([], Edge::Branch(7, 8)),
        block([Op::Init(0)], Edge::Goto(6)),
        block([], Edge::Branch(8, 9)),
        block([], Edge::Return),
        block([], Edge::Return),
        block([], Edge::Return),
    ]);
    let expected = BTreeMap::from([
        (7, vec![resources(0, true, &[(1, 0), (3, 0)])]),
        (8, vec![resources(0, true, &[(1, 0), (3, 0), (5, 0)])]),
        (9, vec![resources(0, true, &[(3, 0), (5, 0)])]),
    ]);
    let flow = koven_offline_kernel::cleanup::flow_flags(graph.graph().input()).unwrap();
    assert_eq!(flow.returns, expected);
    check_small(&graph, expected);
}

#[test]
fn an_empty_arm_keeps_both_other_origins_and_clears_always_owned() {
    for empty_arm in [1, 3, 4] {
        let mut blocks = vec![
            block([], Edge::Branch(1, 2)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([], Edge::Branch(3, 4)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([Op::Init(0)], Edge::Goto(5)),
            block([], Edge::Return),
        ];
        blocks[empty_arm] = block([], Edge::Goto(5));
        let sites: Vec<_> = [1, 3, 4]
            .into_iter()
            .filter(|&arm| arm != empty_arm)
            .map(|arm| (arm, 0))
            .collect();
        check_small(
            &checked(blocks),
            BTreeMap::from([(5, vec![resources(0, false, &sites)])]),
        );
    }
}

#[test]
fn reinitializing_the_consumed_owner_preserves_both_native_case_origins() {
    // 原生对照中，consume 在 join 前析构旧形参。两条路径在共同出口都先析构 unrelated。
    let graph = checked(vec![
        block([Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
        block([call(OWN, 0), Op::Init(0)], Edge::Goto(3)),
        block([], Edge::Goto(3)),
        block([], Edge::Return),
    ]);
    for (arm, current) in [(1, action(0, 1, 1)), (2, action(0, 0, 0))] {
        assert_eq!(
            plan_path(&graph, &[0, arm, 3]),
            Ok(vec![action(1, 0, 1), current])
        );
    }
    check_small(
        &graph,
        BTreeMap::from([(
            3,
            vec![
                resources(1, true, &[(0, 1)]),
                resources(0, true, &[(0, 0), (1, 1)]),
            ],
        )]),
    );
}

#[test]
fn transferred_origins_follow_the_current_owner_until_consumed() {
    let graph = checked(vec![
        block([], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(3)),
        block([Op::Init(0)], Edge::Goto(3)),
        block([Op::Transfer { from: 0, to: 1 }], Edge::Branch(4, 5)),
        block([], Edge::Return),
        block([call(OWN, 1)], Edge::Return),
    ]);
    check_small(
        &graph,
        BTreeMap::from([
            (4, vec![resources(1, true, &[(1, 0), (2, 0)])]),
            (5, vec![]),
        ]),
    );
}

#[test]
fn reachable_opaque_replacement_prevents_an_identity_summary() {
    let opaque = block([Op::Init(0), call(INOUT, 0)], Edge::Return);
    let graph = checked(vec![block([], Edge::Return), opaque.clone()]);
    check_small(&graph, BTreeMap::from([(0, vec![])]));
    let graph = checked(vec![
        block([], Edge::Branch(1, 2)),
        block([], Edge::Return),
        opaque,
    ]);
    assert_eq!(
        return_resources(&graph),
        Err(Failure::Unsupported("opaque inout may replace a resource"))
    );
}

#[test]
fn thirty_optional_replacements_keep_all_thirty_one_origins_at_one_exit() {
    let mut blocks = vec![block([Op::Init(0)], Edge::Goto(1))];
    let mut sites = vec![(0, 0)];
    for _ in 0..30 {
        let id = blocks.len();
        blocks.push(block([], Edge::Branch(id + 1, id + 2)));
        blocks.push(block([Op::Move(0), Op::Init(0)], Edge::Goto(id + 3)));
        blocks.push(block([], Edge::Goto(id + 3)));
        sites.push((id + 1, 1));
    }
    let exit = blocks.len();
    blocks.push(block([], Edge::Return));
    let graph = checked(blocks);
    assert_eq!(
        plan(&graph),
        Err(Failure::Unsupported(
            "cleanup exceeds the 4096 reachable path-prefix budget"
        ))
    );
    assert_eq!(
        return_resources(&graph),
        Ok(BTreeMap::from([(exit, vec![resources(0, true, &sites)])]))
    );
}
