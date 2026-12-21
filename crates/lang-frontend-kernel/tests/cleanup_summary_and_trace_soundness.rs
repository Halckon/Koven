//! `cleanup` 返回汇总（`uniform_returns` / `conditional_returns` / `plan` / `verify`）与
//! `cleanup::trace`（`Replay` / `all_returns` / `replay` / `verify`）的代数一致性与可靠性验证。
//!
//! 重点覆盖：
//! - 菱形与三路合流上的 `uniform_returns` / `conditional_returns` 同 `plan` 逐路径汇总的等价性；
//! - `Init`、`Transfer`、`ReplaceFresh`、`ReplaceFrom`（含自赋值）、`CallUnit(Own)`、`Move` 与
//!   `StorageLive`/`StorageDead` 下的实例守恒（每个 `LexicalResource` 实例恰好处置一次）；
//! - 跨越 `steps <= 8` 前缀扫描阈值（0..=10 轮）的循环 `occurrence` 编号精确性；
//! - `Replay::verify` 对截断、重复、交换、错 `owner`/错 `occurrence` 的拒绝以及路径校验优先。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use lang_frontend_kernel::cleanup::{
    self, Action, GuardedAction, ResourceId, conditional_returns, uniform_returns,
};
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership;

const SITE: Span = Span { start: 1, end: 2 };

fn stmt(op: Op) -> Statement {
    Statement { op, span: SITE }
}

fn block(ops: impl IntoIterator<Item = Op>, edge: Edge) -> Block {
    Block {
        statements: ops.into_iter().map(stmt).collect(),
        edge,
        span: SITE,
    }
}

fn arg(local: usize) -> Argument {
    Argument {
        local,
        span: SITE,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn owned_local(ty: usize, mutable: bool, scoped: bool) -> Local {
    Local {
        ty,
        mutable,
        scoped,
        root: Root::Owned,
    }
}

/// 独立验证单条轨迹上的资源守恒与返回逆序。
fn assert_trace_conservation(input: &Input, path: &[usize], events: &[Event]) {
    let mut disposed: BTreeSet<(ResourceId, usize)> = BTreeSet::new();
    let mut block_visits = vec![0usize; input.blocks.len()];
    let mut expected_instances: BTreeSet<(ResourceId, usize)> = BTreeSet::new();

    for &block_id in path {
        block_visits[block_id] += 1;
        let occurrence = block_visits[block_id];
        for (init_index, s) in input.blocks[block_id].statements.iter().enumerate() {
            let local = match s.op {
                Op::Init(l) | Op::ReplaceFresh(l) => l,
                _ => continue,
            };
            if input.types[input.locals[local].ty] == TypeClass::LexicalResource {
                expected_instances.insert((
                    ResourceId {
                        block: block_id,
                        init_index,
                    },
                    occurrence,
                ));
            }
        }
    }

    let mut last_return_owner: Option<usize> = None;
    for ev in events {
        assert!(
            ev.step < path.len(),
            "event step {} out of path len {}",
            ev.step,
            path.len()
        );
        let key = (ev.instance.site, ev.instance.occurrence);
        assert!(
            expected_instances.contains(&key),
            "phantom instance {:?} on path {:?}",
            ev.instance,
            path
        );
        assert!(
            disposed.insert(key),
            "instance {:?} disposed more than once",
            ev.instance
        );
        if ev.disposition == Disposition::Return {
            assert_eq!(ev.step, path.len() - 1);
            assert_eq!(ev.statement, input.blocks[path[ev.step]].statements.len());
            if let Some(prev) = last_return_owner {
                assert!(
                    prev > ev.owner,
                    "return drops not in strictly descending owner order: {prev} -> {}",
                    ev.owner
                );
            }
            last_return_owner = Some(ev.owner);
        }
    }

    assert_eq!(
        expected_instances, disposed,
        "resource leak or missing disposition on path {path:?}"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArmKind {
    Empty,
    InitOnly,
    InitThenMove,
    InitTransferTo1,
}

const ARMS: [ArmKind; 4] = [
    ArmKind::Empty,
    ArmKind::InitOnly,
    ArmKind::InitThenMove,
    ArmKind::InitTransferTo1,
];

fn arm_ops(kind: ArmKind) -> Vec<Op> {
    match kind {
        ArmKind::Empty => vec![],
        ArmKind::InitOnly => vec![Op::Init(0)],
        ArmKind::InitThenMove => vec![Op::Init(0), Op::Move(0)],
        ArmKind::InitTransferTo1 => vec![Op::Init(0), Op::Transfer { from: 0, to: 1 }],
    }
}

fn join_oracle(plan: &cleanup::Plan, ret_block: usize) -> Result<Vec<GuardedAction>, ()> {
    let mut per_owner: BTreeMap<usize, Vec<Option<ResourceId>>> = BTreeMap::new();
    let paths: Vec<_> = plan
        .iter()
        .filter(|(path, _)| path.last() == Some(&ret_block))
        .collect();
    let all_owners: BTreeSet<usize> = paths
        .iter()
        .flat_map(|(_, actions)| actions.iter().map(|a| a.owner))
        .collect();

    for &owner in &all_owners {
        let entry = per_owner.entry(owner).or_default();
        for (_, actions) in &paths {
            let found = actions
                .iter()
                .find(|a| a.owner == owner)
                .map(|a| a.resource);
            entry.push(found);
        }
    }

    let mut result = Vec::new();
    for (&owner, slots) in per_owner.iter().rev() {
        let mut distinct: BTreeSet<ResourceId> = BTreeSet::new();
        let mut has_none = false;
        for &slot in slots {
            match slot {
                Some(r) => {
                    distinct.insert(r);
                }
                None => has_none = true,
            }
        }
        if distinct.len() > 1 {
            return Err(());
        }
        let resource = *distinct.iter().next().expect("owner appears on >= 1 path");
        let action = Action { owner, resource };
        if has_none {
            result.push(GuardedAction::IfOwned(action));
        } else {
            result.push(GuardedAction::Always(action));
        }
    }
    Ok(result)
}

#[test]
fn diamond_and_shared_init_join_summaries_match_path_plan_exhaustively() {
    // 1) 菱形两臂各用独立 Init，测试 Empty / Init / Move / Transfer 全 4x4=16 组合。
    for left in ARMS {
        for right in ARMS {
            let input = Input {
                source_len: 2,
                types: vec![TypeClass::LexicalResource],
                locals: vec![owned_local(0, true, false), owned_local(0, true, false)],
                callees: vec![],
                entry: 0,
                blocks: vec![
                    block([], Edge::Branch(1, 2)),
                    block(arm_ops(left), Edge::Goto(3)),
                    block(arm_ops(right), Edge::Goto(3)),
                    block([], Edge::Return),
                ],
            };
            let checked = ownership::analyze(graph::validate(input.clone()).unwrap()).unwrap();
            let plan = cleanup::plan(&checked).unwrap();
            cleanup::verify(&checked, &plan).unwrap();

            let traces = trace::all_returns(&input).unwrap();
            assert_eq!(traces.len(), plan.len());
            for (path, events) in &traces {
                assert_trace_conservation(&input, path, events);
                let plan_ret = cleanup::plan_path(&checked, path).unwrap();
                assert_eq!(plan_ret, plan[path]);
                let trace_ret: Vec<Action> = events
                    .iter()
                    .filter(|e| e.disposition == Disposition::Return)
                    .map(|e| Action {
                        owner: e.owner,
                        resource: e.instance.site,
                    })
                    .collect();
                assert_eq!(trace_ret, plan_ret);
            }

            let oracle = join_oracle(&plan, 3);
            match oracle {
                Ok(expected) => {
                    let cond = conditional_returns(&checked).unwrap();
                    assert_eq!(cond[&3], expected, "left={left:?} right={right:?}");
                    let all_always = expected
                        .iter()
                        .all(|a| matches!(a, GuardedAction::Always(_)));
                    if all_always {
                        let uni = uniform_returns(&checked).unwrap();
                        let expected_uni: Vec<Action> = expected
                            .into_iter()
                            .map(|a| match a {
                                GuardedAction::Always(act) => act,
                                GuardedAction::IfOwned(_) => unreachable!(),
                            })
                            .collect();
                        assert_eq!(uni[&3], expected_uni, "left={left:?} right={right:?}");
                    } else {
                        assert_eq!(
                            uniform_returns(&checked),
                            Err(Failure::Unsupported("return cleanup depends on the path")),
                            "left={left:?} right={right:?}"
                        );
                    }
                }
                Err(()) => {
                    assert_eq!(
                        conditional_returns(&checked),
                        Err(Failure::Unsupported(
                            "return has multiple resource identities for an owner"
                        )),
                        "left={left:?} right={right:?}"
                    );
                    assert_eq!(
                        uniform_returns(&checked),
                        Err(Failure::Unsupported("return cleanup depends on the path")),
                        "left={left:?} right={right:?}"
                    );
                }
            }
        }
    }

    // 2) 共享入口 Init 后在分支内条件 Move / Transfer / 保留，确认 IfOwned 与 Always 精确区分。
    let shared_cases = [
        (vec![], vec![Op::Move(0)]),
        (vec![Op::Move(0)], vec![Op::Move(0)]),
        (vec![], vec![]),
        (
            vec![Op::Transfer { from: 0, to: 1 }],
            vec![Op::Transfer { from: 0, to: 1 }],
        ),
        (vec![Op::Transfer { from: 0, to: 1 }], vec![]),
    ];
    for (left_ops, right_ops) in shared_cases {
        let input = Input {
            source_len: 2,
            types: vec![TypeClass::LexicalResource],
            locals: vec![owned_local(0, true, false), owned_local(0, true, false)],
            callees: vec![],
            entry: 0,
            blocks: vec![
                block([Op::Init(0)], Edge::Branch(1, 2)),
                block(left_ops, Edge::Goto(3)),
                block(right_ops, Edge::Goto(3)),
                block([], Edge::Return),
            ],
        };
        let checked = ownership::analyze(graph::validate(input.clone()).unwrap()).unwrap();
        let plan = cleanup::plan(&checked).unwrap();
        let expected = join_oracle(&plan, 3).expect("single Init cannot produce Multiple");
        assert_eq!(conditional_returns(&checked).unwrap()[&3], expected);
    }
}

#[test]
fn trace_conservation_and_mutation_rejection_for_replace_transfer_and_own_calls() {
    let input = Input {
        source_len: 2,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            owned_local(0, true, false),
            owned_local(0, true, false),
            owned_local(0, true, false),
        ],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![block(
            [
                Op::Init(0),
                Op::Init(1),
                Op::ReplaceFresh(0),
                Op::ReplaceFrom {
                    source: arg(0),
                    to: 0,
                },
                Op::ReplaceFrom {
                    source: arg(1),
                    to: 0,
                },
                Op::Transfer { from: 0, to: 2 },
                Op::CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![arg(2)],
                },
            ],
            Edge::Return,
        )],
    };
    let replay = trace::Replay::new(&input).unwrap();
    let events = replay.replay(&[0]).unwrap();
    assert_trace_conservation(&input, &[0], &events);
    assert_eq!(trace::replay(&input, &[0]), Ok(events.clone()));
    assert_eq!(trace::all_returns(&input).unwrap()[&vec![0]], events);
    assert_eq!(replay.verify(&[0], &events), Ok(()));
    assert_eq!(trace::verify(&input, &[0], &events), Ok(()));

    // 自赋值不能产生额外的析构事件；总事件数 = ReplaceFresh 覆盖 + ReplaceFrom 覆盖 + Own 调用。
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].disposition, Disposition::Overwrite);
    assert_eq!(events[1].disposition, Disposition::Overwrite);
    assert_eq!(events[2].disposition, Disposition::Own { argument: 0 });

    // 任意单事件截断、复制、相邻交换、owner/occurrence 篡改都必须被 verify 拒绝。
    for i in 0..events.len() {
        let mut truncated = events.clone();
        truncated.remove(i);
        assert!(matches!(
            replay.verify(&[0], &truncated),
            Err(Failure::Invalid(_))
        ));
        let mut duplicated = events.clone();
        duplicated.insert(i, events[i]);
        assert!(matches!(
            replay.verify(&[0], &duplicated),
            Err(Failure::Invalid(_))
        ));
        let mut bad_owner = events.clone();
        bad_owner[i].owner ^= 1;
        assert!(matches!(
            replay.verify(&[0], &bad_owner),
            Err(Failure::Invalid(_))
        ));
        let mut bad_occ = events.clone();
        bad_occ[i].instance.occurrence += 1;
        assert!(matches!(
            replay.verify(&[0], &bad_occ),
            Err(Failure::Invalid(_))
        ));
    }
    for i in 0..events.len() - 1 {
        let mut swapped = events.clone();
        swapped.swap(i, i + 1);
        assert!(matches!(
            replay.verify(&[0], &swapped),
            Err(Failure::Invalid(_))
        ));
    }
    // 尾部多出未知事件也必须拒绝。
    let mut extra = events.clone();
    extra.push(events[0]);
    assert!(matches!(
        replay.verify(&[0], &extra),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn loop_trace_occurrence_remains_exact_past_prefix_scan_threshold() {
    let input = Input {
        source_len: 2,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(0, false, true)],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block([], Edge::Branch(1, 2)),
            block(
                [Op::StorageLive(0), Op::Init(0), Op::StorageDead(0)],
                Edge::Branch(1, 2),
            ),
            block([], Edge::Return),
        ],
    };
    let replay = trace::Replay::new(&input).unwrap();
    // 覆盖 0..=10 轮：当 iterations >= 8 时路径长度 >= 10，越过 trace.rs 中 steps <= 8 的快路径阈值。
    for iterations in 0..=10usize {
        let mut path = vec![0];
        path.extend(std::iter::repeat_n(1, iterations));
        path.push(2);
        let events = replay.replay(&path).unwrap();
        assert_trace_conservation(&input, &path, &events);
        assert_eq!(events.len(), iterations);
        for (idx, ev) in events.iter().enumerate() {
            assert_eq!(ev.step, idx + 1);
            assert_eq!(ev.statement, 2);
            assert_eq!(ev.owner, 0);
            assert_eq!(ev.disposition, Disposition::StorageDead);
            assert_eq!(
                ev.instance,
                Instance {
                    site: ResourceId {
                        block: 1,
                        init_index: 1,
                    },
                    occurrence: idx + 1,
                }
            );
        }
        assert_eq!(replay.verify(&path, &events), Ok(()));
        if iterations > 0 {
            let mut wrong = events;
            wrong[iterations - 1].instance.occurrence += 1;
            assert!(matches!(
                replay.verify(&path, &wrong),
                Err(Failure::Invalid(_))
            ));
        }
    }
}

#[test]
fn replay_verify_prioritizes_malformed_path_over_candidate_mismatch() {
    let input = Input {
        source_len: 2,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(0, false, false)],
        callees: vec![],
        entry: 0,
        blocks: vec![block([Op::Init(0)], Edge::Goto(1)), block([], Edge::Return)],
    };
    let replay = trace::Replay::new(&input).unwrap();
    let bogus = [Event {
        step: 99,
        statement: 99,
        owner: 99,
        instance: Instance {
            site: ResourceId {
                block: 99,
                init_index: 99,
            },
            occurrence: 99,
        },
        disposition: Disposition::Move,
    }];
    assert_eq!(
        replay.verify(&[0], &bogus),
        Err(Failure::Invalid("path must end at a return"))
    );
    assert_eq!(
        replay.verify(&[1], &bogus),
        Err(Failure::Invalid("path must start at the entry"))
    );
    assert_eq!(
        replay.verify(&[0, 0, 1], &bogus),
        Err(Failure::Invalid("path does not follow a CFG edge"))
    );
}
