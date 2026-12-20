use super::return_flags::write;
use super::return_resources::resources;
use super::{INOUT, OWN, SITE, block, call, input_with_locals};
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::Disposition::{Overwrite, Return, StorageDead};
use lang_frontend_kernel::cleanup::{FlowFlagPlan, dag_flags, flow_flags, trace};
use lang_frontend_kernel::input::{Argument, BlockId, Edge, Input, Op, TypeClass};
use std::collections::{BTreeMap, BTreeSet};

#[path = "../support/flow_paths.rs"]
mod flow_paths;

fn matches_path(input: &Input, plan: &FlowFlagPlan, path: &[BlockId]) -> bool {
    let events = trace::replay(input, path).unwrap();
    flow_paths::matches_events(input, plan, path, &events)
}

#[test]
fn entry_backedge_keeps_the_initial_empty_visit_and_reuses_the_static_site() {
    let input = input_with_locals(
        vec![
            block([Op::ReplaceFresh(0)], Edge::Branch(0, 1)),
            block([], Edge::Return),
        ],
        1,
    );
    assert_eq!(
        dag_flags(&input).unwrap_err(),
        Failure::Unsupported("reachable cycle")
    );
    let plan = flow_flags(&input).unwrap();
    assert_eq!(
        plan.overwrites,
        BTreeMap::from([((0, 0), resources(0, false, &[(0, 0)]))])
    );
    assert_eq!(plan.returns[&1], [resources(0, true, &[(0, 0)])]);
    assert_eq!(plan.flags, BTreeSet::from([0]));
    assert_eq!(plan.writes, BTreeMap::from([(0, vec![write(0, 0, true)])]));
    let path = [0, 0, 0, 1];
    assert!(matches_path(&input, &plan, &[0, 1]));
    assert!(matches_path(&input, &plan, &path));
    let events = trace::replay(&input, &path).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.instance.occurrence)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );

    // 两份错误计划的出口都正确。首轮不应析构，后续各轮必须先回收旧实例。
    let mut bad = plan;
    bad.overwrites.get_mut(&(0, 0)).unwrap().always_owned = true;
    assert!(!matches_path(&input, &bad, &[0, 1]));
    bad.overwrites.clear();
    assert!(!matches_path(&input, &bad, &path));
}

fn consumed_in_loop() -> Input {
    input_with_locals(
        vec![
            block([Op::Init(0)], Edge::Goto(1)),
            block([], Edge::Branch(2, 3)),
            block([], Edge::Return),
            block([Op::ReplaceFresh(0), call(OWN, 0)], Edge::Goto(1)),
        ],
        1,
    )
}

#[test]
fn losing_occupancy_without_adding_an_origin_reaches_the_exit() {
    // 首次到达出口时持有入口实例。经过回边后为空，来源集合没有增长。
    let input = consumed_in_loop();
    let plan = flow_flags(&input).unwrap();
    assert!(matches_path(&input, &plan, &[0, 1, 2]));
    let path = [0, 1, 3, 1, 3, 1, 2];
    assert!(matches_path(&input, &plan, &path));
    let old = resources(0, false, &[(0, 0)]);
    assert_eq!(plan.overwrites[&(3, 0)], old);
    assert_eq!(plan.returns[&2], [old]);
    assert_eq!(plan.flags, BTreeSet::from([0]));
    assert_eq!(
        plan.writes,
        BTreeMap::from([
            (0, vec![write(0, 0, true)]),
            (3, vec![write(0, 0, true), write(1, 0, false)]),
        ])
    );
    let mut bad = plan;
    bad.writes.get_mut(&3).unwrap().pop();
    assert!(!matches_path(&input, &bad, &path));
}

#[test]
fn the_replacement_must_set_the_flag_even_if_the_next_call_clears_it() {
    let input = consumed_in_loop();
    let traces = [
        vec![0, 1, 2],
        vec![0, 1, 3, 1, 2],
        vec![0, 1, 3, 1, 3, 1, 2],
    ]
    .into_iter()
    .map(|path| {
        let events = trace::replay(&input, &path).unwrap();
        (path, events)
    })
    .collect();
    let mut plan = flow_flags(&input).unwrap();
    assert_eq!(
        flow_paths::verify_bounded_returns(&input, &plan, &traces),
        Ok(())
    );

    // 四种写入都能得到正确的出口动作，不能仅凭最终标志核销中间状态。
    let set = write(0, 0, true);
    let clear = write(1, 0, false);
    for (fault, writes) in [
        ("duplicate", vec![set, clear, clear]),
        ("missing", vec![clear]),
        ("late", vec![write(1, 0, true), clear]),
        ("wrong", vec![write(0, 0, false), clear]),
    ] {
        plan.writes.insert(3, writes);
        assert_eq!(
            flow_paths::verify_bounded_returns(&input, &plan, &traces),
            Err(Failure::Invalid("unwitnessed cleanup plan entry")),
            "{fault}"
        );
    }
}

#[test]
fn bounded_returns_require_the_middle_exit_and_no_additional_lap() {
    let input = consumed_in_loop();
    let plan = flow_flags(&input).unwrap();
    let paths = [
        vec![0, 1, 2],
        vec![0, 1, 3, 1, 2],
        vec![0, 1, 3, 1, 3, 1, 2],
    ];
    let mut traces: BTreeMap<_, _> = paths
        .iter()
        .map(|p| (p.clone(), trace::replay(&input, p).unwrap()))
        .collect();
    // 每条剩余路径都正确，仍不能放过缺失的一轮或混入界外轨迹。
    let check = |traces: &BTreeMap<_, _>| flow_paths::verify_bounded_returns(&input, &plan, traces);
    assert_eq!(check(&traces), Ok(()));
    let one_lap = traces.remove(&paths[1]).unwrap();
    assert_eq!(check(&traces), Err(Failure::Invalid("missing return path")));
    traces.insert(paths[1].clone(), one_lap);
    let extra = vec![0, 1, 3, 1, 3, 1, 3, 1, 2];
    let events = trace::replay(&input, &extra).unwrap();
    traces.insert(extra, events);
    assert_eq!(
        check(&traces),
        Err(Failure::Invalid("unexpected return path"))
    );
}

#[test]
fn lexical_drops_cannot_also_be_immediate_releases() {
    let input = input_with_locals(vec![block([Op::Init(0)], Edge::Return)], 1);
    let mut plan = flow_flags(&input).unwrap();
    let traces = trace::all_returns(&input).unwrap();
    assert_eq!(
        flow_paths::verify_bounded_returns(&input, &plan, &traces),
        Ok(())
    );
    plan.immediate.returns = plan.returns.clone();
    assert_eq!(
        flow_paths::verify_bounded_returns(&input, &plan, &traces),
        Err(Failure::Invalid("extra immediate release"))
    );
}

#[test]
fn rotating_owners_need_multiple_rounds_to_collect_all_origins_but_no_flags() {
    let input = input_with_locals(
        vec![
            block([Op::Init(0), Op::Init(1), Op::Init(2)], Edge::Goto(1)),
            block([], Edge::Branch(2, 3)),
            block(
                [
                    Op::Transfer { from: 0, to: 3 },
                    Op::Transfer { from: 1, to: 0 },
                    Op::Transfer { from: 2, to: 1 },
                    Op::Transfer { from: 3, to: 2 },
                ],
                Edge::Goto(1),
            ),
            block([], Edge::Return),
        ],
        4,
    );
    let plan = flow_flags(&input).unwrap();
    assert_eq!(
        plan.returns[&3],
        [2, 1, 0].map(|owner| resources(owner, true, &[(0, 0), (0, 1), (0, 2)]))
    );
    assert!(plan.flags.is_empty() && plan.writes.is_empty() && plan.overwrites.is_empty());
    let path = [0, 1, 2, 1, 2, 1, 3];
    assert!(matches_path(&input, &plan, &path));
    let mut bad = plan;
    bad.returns.get_mut(&3).unwrap().reverse();
    assert!(!matches_path(&input, &bad, &path));
}

fn reopened_slots() -> Input {
    let mut input = input_with_locals(
        vec![
            block([Op::StorageLive(0)], Edge::Branch(1, 2)),
            block([Op::Init(0)], Edge::Goto(2)),
            block(
                [
                    Op::StorageDead(0),
                    Op::StorageLive(0),
                    Op::Init(0),
                    Op::ReplaceFrom {
                        source: Argument {
                            local: 0,
                            span: SITE,
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        },
                        to: 0,
                    },
                    Op::ReplaceFrom {
                        source: Argument {
                            local: 0,
                            span: SITE,
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        },
                        to: 1,
                    },
                    Op::StorageDead(0),
                ],
                Edge::Goto(0),
            ),
            // 不可达块不产生标志写入，也不因调用效果而拒绝整图。
            block([Op::ReplaceFresh(1), call(INOUT, 1)], Edge::Return),
        ],
        2,
    );
    input.locals[0].scoped = true;
    input
}

#[test]
fn reopened_slots_drop_only_the_selected_instances_at_the_original_statements() {
    let mut input = reopened_slots();
    input.blocks[2].edge = Edge::Branch(0, 3);
    input.blocks[3] = block([], Edge::Return);
    let path = [0, 1, 2, 0, 2, 0, 1, 2, 3];
    let plan = flow_flags(&input).unwrap();
    assert!(matches_path(&input, &plan, &path));

    // 第一、三轮各关闭一个可选局部。每轮的另一个实例转入根槽，活到下一次覆盖或返回。
    let events = trace::replay(&input, &path).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.disposition,
                e.instance.site.block,
                e.instance.site.init_index,
                e.instance.occurrence
            ))
            .collect::<Vec<_>>(),
        [
            (StorageDead, 1, 0, 1),
            (Overwrite, 2, 2, 1),
            (StorageDead, 1, 0, 2),
            (Overwrite, 2, 2, 2),
            (Return, 2, 2, 3)
        ]
    );

    // 只改动作种类、语句位置或静态来源，仍须分别发现差异。
    let mut bad = flow_flags(&input).unwrap();
    let old = bad.storage_ends.remove(&(2, 0)).unwrap();
    bad.overwrites.insert((2, 0), old);
    assert!(!matches_path(&input, &bad, &path));

    let mut bad = flow_flags(&input).unwrap();
    let old = bad.overwrites.remove(&(2, 4)).unwrap();
    bad.overwrites.insert((2, 3), old);
    assert!(!matches_path(&input, &bad, &path));

    let mut bad = flow_flags(&input).unwrap();
    bad.overwrites.get_mut(&(2, 4)).unwrap().origins = plan.storage_ends[&(2, 0)].origins.clone();
    assert!(!matches_path(&input, &bad, &path));

    // 提前置位会在首轮析构空的根槽，块末和出口的标志却仍正确。
    let mut bad = plan;
    bad.writes.get_mut(&2).unwrap().insert(2, write(3, 1, true));
    assert!(!matches_path(&input, &bad, &path));
}

#[test]
fn nonreturning_loop_still_cleans_each_reopened_slot_and_the_previous_iterations_owner() {
    let mut input = reopened_slots();
    let plan = flow_flags(&input).unwrap();
    assert!(plan.returns.is_empty());
    assert_eq!(
        plan.storage_ends,
        BTreeMap::from([((2, 0), resources(0, false, &[(1, 0)]))])
    );
    assert_eq!(
        plan.overwrites,
        BTreeMap::from([((2, 4), resources(1, false, &[(2, 2)]))])
    );
    assert_eq!(plan.flags, BTreeSet::from([0, 1]));
    assert_eq!(
        plan.writes,
        BTreeMap::from([
            (1, vec![write(0, 0, true)]),
            (
                2,
                vec![
                    write(0, 0, false),
                    write(2, 0, true),
                    write(4, 0, false),
                    write(4, 1, true),
                    write(5, 0, false)
                ]
            ),
        ])
    );
    // 去掉回边，保持相同的显式开闭和同槽赋值，两种查询应给出相同计划。
    input.blocks[2].edge = Edge::Return;
    assert_eq!(flow_flags(&input).unwrap(), dag_flags(&input).unwrap());
}

#[test]
fn structural_errors_then_loop_carried_ownership_errors_precede_opaque_effects() {
    let mut input = input_with_locals(
        vec![
            block([Op::Init(0), call(INOUT, 0)], Edge::Goto(1)),
            block([Op::Move(0)], Edge::Goto(1)),
            block([], Edge::Goto(9)),
        ],
        1,
    );
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Invalid("invalid successor block")
    );
    input.blocks[2].edge = Edge::Return;
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: SITE,
            conflict: None,
        }
    );
    input.blocks[1].statements.clear();
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Unsupported("opaque inout may replace a resource")
    );
}

// 把纯移动类型改记为词法资源，同一图的全词法计划可逐路径对照轨迹。
fn as_lexical(input: &Input) -> Input {
    let mut lexical = input.clone();
    for ty in &mut lexical.types {
        if *ty == TypeClass::PureMoveOnly {
            *ty = TypeClass::LexicalResource;
        }
    }
    lexical
}

// 混合计划的两类动作合并回同一位置。出口按逆声明序，即持有槽编号降序。
fn merged(input: &Input, mut plan: FlowFlagPlan) -> FlowFlagPlan {
    let pure = |owner: usize| input.types[input.locals[owner].ty] == TypeClass::PureMoveOnly;
    for slot in plan.returns.values().flatten() {
        assert!(!pure(slot.owner));
    }
    for (block, slots) in std::mem::take(&mut plan.immediate.returns) {
        assert!(!slots.is_empty() && slots.iter().all(|s| pure(s.owner)));
        let exit = plan.returns.get_mut(&block).unwrap();
        exit.extend(slots);
        exit.sort_by_key(|s| std::cmp::Reverse(s.owner));
    }
    for (lexical, immediate) in [
        (
            &mut plan.overwrites,
            std::mem::take(&mut plan.immediate.overwrites),
        ),
        (
            &mut plan.storage_ends,
            std::mem::take(&mut plan.immediate.storage_ends),
        ),
    ] {
        assert!(lexical.values().all(|s| !pure(s.owner)));
        assert!(immediate.values().all(|s| pure(s.owner)));
        lexical.extend(immediate);
    }
    plan
}

#[test]
fn loop_plans_release_pure_slots_where_the_all_lexical_plan_drops_them() {
    // 回边上每轮重开并离域的槽，以及槽间赋值，全部改为纯移动。
    let mut reopened = reopened_slots();
    reopened.blocks[2].edge = Edge::Branch(0, 3);
    reopened.blocks[3] = block([], Edge::Return);
    reopened.types[0] = TypeClass::PureMoveOnly;
    // 纯移动槽经回边移空，词法槽每轮被覆盖，两者在同一出口合流。
    let mut mixed = input_with_locals(
        vec![
            block([Op::Init(0), Op::Init(1)], Edge::Goto(1)),
            block([], Edge::Branch(2, 3)),
            block([], Edge::Return),
            block(
                [Op::ReplaceFresh(0), call(OWN, 0), Op::ReplaceFresh(1)],
                Edge::Goto(1),
            ),
        ],
        2,
    );
    mixed.types.push(TypeClass::PureMoveOnly);
    mixed.types.swap(0, 1);
    mixed.locals[1].ty = 1;
    for (input, paths) in [
        (
            reopened,
            vec![vec![0, 2, 3], vec![0, 1, 2, 0, 2, 0, 1, 2, 3]],
        ),
        (mixed, vec![vec![0, 1, 2], vec![0, 1, 3, 1, 3, 1, 2]]),
    ] {
        let plan = flow_flags(&input).unwrap();
        assert!(
            !plan.immediate.overwrites.is_empty()
                || !plan.immediate.storage_ends.is_empty()
                || !plan.immediate.returns.is_empty()
        );
        let lexical = as_lexical(&input);
        let reference = flow_flags(&lexical).unwrap();
        for path in &paths {
            assert!(matches_path(&lexical, &reference, path));
        }
        assert_eq!(merged(&input, plan), reference);
    }
}
