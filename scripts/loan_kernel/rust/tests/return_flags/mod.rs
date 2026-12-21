use super::return_resources::resources;
use super::{INOUT, block, call, checked, input_with_locals};
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    FlagWrite, ResourceId, ReturnFlagPlan, dag_flags, flow_flags, plan, return_flags,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{Argument, Edge, LocalId, Mode, Op, Parameter, Span};
use lang_frontend_kernel::ownership::{Checked, analyze};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn write(statement: usize, owner: LocalId, owned: bool) -> FlagWrite {
    FlagWrite {
        statement,
        owner,
        owned,
    }
}

fn equivalent_root_plan(graph: &Checked) -> ReturnFlagPlan {
    let result = return_flags(graph).unwrap();
    let dag = dag_flags(graph.graph().input()).unwrap();
    assert_eq!(flow_flags(graph.graph().input()).unwrap(), dag);
    assert!(dag.storage_ends.is_empty());
    assert_eq!(dag.returns, result.returns);
    assert_eq!(dag.overwrites, result.overwrites);
    assert_eq!(dag.flags, result.flags);
    assert_eq!(dag.writes, result.writes);
    result
}

// 独立执行仅由查询产出的标志写入，再与逐路径实际持有者及其析构次序核对。
fn check_paths(graph: &Checked) {
    let result = equivalent_root_plan(graph);
    for (path, actions) in plan(graph).unwrap() {
        let mut occupied = BTreeSet::new();
        for block in &path {
            for update in result.writes.get(block).into_iter().flatten() {
                assert!(result.flags.contains(&update.owner));
                if update.owned {
                    occupied.insert(update.owner);
                } else {
                    occupied.remove(&update.owner);
                }
            }
        }
        let selected: Vec<_> = result.returns[path.last().unwrap()]
            .iter()
            .filter(|slot| slot.always_owned || occupied.contains(&slot.owner))
            .collect();
        let owners: Vec<_> = selected.iter().map(|slot| slot.owner).collect();
        assert_eq!(
            owners,
            actions.iter().map(|a| a.owner).collect::<Vec<_>>(),
            "路径 {path:?}"
        );
        for (slot, action) in selected.into_iter().zip(actions) {
            assert!(slot.origins.contains(&action.resource), "路径 {path:?}");
        }
    }
}

#[test]
fn only_the_first_storage_end_needs_a_flag_and_reopening_does_not_reuse_the_old_value() {
    let mut input = input_with_locals(
        vec![
            block([Op::StorageLive(0)], Edge::Branch(1, 2)),
            block([Op::Init(0)], Edge::Goto(2)),
            block(
                [
                    Op::StorageDead(0),
                    Op::StorageLive(0),
                    // 重开后的第一次赋值没有旧值可覆盖。
                    Op::ReplaceFresh(0),
                    Op::Transfer { from: 0, to: 1 },
                    Op::StorageDead(0),
                ],
                Edge::Return,
            ),
        ],
        2,
    );
    input.locals[0].scoped = true;
    let plan = dag_flags(&input).unwrap();
    assert_eq!(
        plan.storage_ends,
        BTreeMap::from([((2, 0), resources(0, false, &[(1, 0)]))])
    );
    assert_eq!(
        plan.returns,
        BTreeMap::from([(2, vec![resources(1, true, &[(2, 2)])])])
    );
    assert!(plan.overwrites.is_empty());
    assert_eq!(plan.flags, BTreeSet::from([0]));
    // 离域先读旧标志，再清零。重开的槽在交付后已空，第二次离域没有析构。
    assert_eq!(
        plan.writes,
        BTreeMap::from([
            (1, vec![write(0, 0, true)]),
            (
                2,
                vec![
                    write(0, 0, false),
                    write(2, 0, true),
                    write(3, 0, false),
                    write(4, 0, false)
                ]
            ),
        ])
    );
    assert!(matches!(validate(input), Err(Failure::Unsupported(_))));
}

#[test]
fn distinct_origins_at_storage_end_are_unconditional_while_the_overwrite_reads_its_old_flag() {
    let mut input = input_with_locals(
        vec![
            block([Op::StorageLive(0)], Edge::Branch(1, 2)),
            block([Op::Init(0), Op::Init(1)], Edge::Goto(3)),
            block([Op::Init(0)], Edge::Goto(3)),
            block([Op::ReplaceFresh(1), Op::StorageDead(0)], Edge::Return),
        ],
        2,
    );
    input.locals[0].scoped = true;
    let plan = dag_flags(&input).unwrap();
    assert_eq!(
        plan.storage_ends,
        BTreeMap::from([((3, 1), resources(0, true, &[(1, 0), (2, 0)]))])
    );
    assert_eq!(
        plan.overwrites,
        BTreeMap::from([((3, 0), resources(1, false, &[(1, 1)]))])
    );
    assert_eq!(
        plan.returns,
        BTreeMap::from([(3, vec![resources(1, true, &[(3, 0)])])])
    );
    assert_eq!(plan.flags, BTreeSet::from([1]));
    assert_eq!(
        plan.writes,
        BTreeMap::from([(1, vec![write(1, 1, true)]), (3, vec![write(0, 1, true)])])
    );

    // 去掉显式边界后，两个入口的完整计划应一致，覆盖前摘要仍保留原位置。
    input.locals[0].scoped = false;
    input.blocks[0].statements.clear();
    input.blocks[3].statements.truncate(1);
    let checked = analyze(validate(input).unwrap()).unwrap();
    assert_eq!(equivalent_root_plan(&checked).overwrites, plan.overwrites);
}

#[test]
fn transfer_on_one_arm_clears_the_source_and_sets_the_destination() {
    let graph = checked(vec![
        block([Op::Init(1)], Edge::Branch(1, 2)),
        block([Op::Transfer { from: 1, to: 0 }], Edge::Goto(2)),
        block([], Edge::Return),
    ]);
    let result = return_flags(&graph).unwrap();
    assert_eq!(result.flags, BTreeSet::from([0, 1]));
    assert_eq!(
        result.writes,
        BTreeMap::from([
            (0, vec![write(0, 1, true)]),
            (1, vec![write(0, 1, false), write(0, 0, true)]),
        ])
    );
    check_paths(&graph);
}

#[test]
fn a_transfer_only_writes_its_tracked_operand_even_when_it_is_the_destination() {
    // 通过临时槽往返。只有 owner 1 可能在返回时仍被持有。
    let graph = checked(vec![
        block([Op::Init(1)], Edge::Branch(1, 2)),
        block(
            [
                Op::Transfer { from: 1, to: 0 },
                Op::Transfer { from: 0, to: 1 },
            ],
            Edge::Goto(3),
        ),
        block([Op::Move(1)], Edge::Goto(3)),
        block([], Edge::Return),
    ]);
    let result = return_flags(&graph).unwrap();
    assert_eq!(result.flags, BTreeSet::from([1]));
    assert_eq!(result.writes[&1], [write(0, 1, false), write(1, 1, true)]);
    assert_eq!(result.writes[&2], [write(0, 1, false)]);
    check_paths(&graph);
}

#[test]
fn each_exit_uses_its_own_occupancy_and_keeps_every_possible_origin() {
    let graph = checked(vec![
        block([Op::Init(1)], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Branch(3, 5)),
        block([Op::Move(1), Op::Init(1)], Edge::Branch(4, 5)),
        block([], Edge::Return),
        block([], Edge::Return),
        block([], Edge::Return),
    ]);
    let result = return_flags(&graph).unwrap();
    assert_eq!(result.flags, BTreeSet::from([0]));
    assert_eq!(
        result.writes,
        BTreeMap::from([(1, vec![write(0, 0, true)])])
    );
    assert!(result.returns[&3].iter().all(|slot| slot.always_owned));
    assert_eq!(result.returns[&4].len(), 1);
    let join = &result.returns[&5];
    assert!(join[0].always_owned);
    assert_eq!(
        join[0].origins,
        BTreeSet::from([
            ResourceId {
                block: 0,
                init_index: 0
            },
            ResourceId {
                block: 2,
                init_index: 1
            },
        ])
    );
    assert!(!join[1].always_owned);
    check_paths(&graph);
}

#[test]
fn no_flags_are_needed_for_distinct_origins_when_the_slot_is_always_owned() {
    let graph = checked(vec![
        block([], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(3)),
        block([Op::Init(0)], Edge::Branch(3, 4)),
        block([], Edge::Return),
        block([Op::Move(0)], Edge::Return),
    ]);
    let result = return_flags(&graph).unwrap();
    assert!(result.flags.is_empty() && result.writes.is_empty());
    assert!(result.returns[&3][0].always_owned);
    assert_eq!(result.returns[&3][0].origins.len(), 2);
    assert!(result.returns[&4].is_empty());
    check_paths(&graph);
}

#[test]
fn mixed_call_clears_only_own_arguments_in_source_order_and_reinit_restores_the_flag() {
    let mut input = input_with_locals(
        vec![
            block([Op::Init(0), Op::Init(1), Op::Init(2)], Edge::Branch(1, 3)),
            block(
                [Op::CallUnit {
                    reserved_receiver: false,
                    callee: 2,
                    arguments: [2, 1, 0]
                        .into_iter()
                        .enumerate()
                        .map(|(start, local)| Argument {
                            local,
                            span: Span {
                                start,
                                end: start + 1,
                            },
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        })
                        .collect(),
                }],
                Edge::Branch(2, 3),
            ),
            block([Op::Init(2), Op::Move(1)], Edge::Goto(3)),
            block([], Edge::Return),
        ],
        3,
    );
    input.source_len = 3;
    input.blocks[1].statements[0].span = Span { start: 0, end: 3 };
    input.callees.push(
        [Mode::Own, Mode::Shared, Mode::Own]
            .map(|mode| Parameter { ty: 0, mode })
            .into(),
    );
    let graph = analyze(validate(input).unwrap()).unwrap();
    let result = return_flags(&graph).unwrap();
    assert_eq!(result.flags, BTreeSet::from([0, 1, 2]));
    assert_eq!(result.writes[&1], [write(0, 2, false), write(0, 0, false)]);
    assert_eq!(result.writes[&2], [write(0, 2, true), write(1, 1, false)]);
    assert_eq!(
        result.returns[&3][0].origins,
        BTreeSet::from([
            ResourceId {
                block: 0,
                init_index: 2
            },
            ResourceId {
                block: 2,
                init_index: 0
            },
        ])
    );
    check_paths(&graph);
}

#[test]
fn an_opaque_call_in_a_reachable_arm_blocks_delivery_even_without_flags() {
    let opaque = block([Op::Init(0), call(INOUT, 0)], Edge::Return);
    let graph = checked(vec![
        block([], Edge::Branch(1, 2)),
        block([], Edge::Return),
        opaque.clone(),
    ]);
    assert_eq!(
        return_flags(&graph).unwrap_err(),
        Failure::Unsupported("opaque inout may replace a resource")
    );

    // 入口不为零，不可达的实际写入、inout 及显式寿命边界均不进入结果。
    let mut input = input_with_locals(
        vec![
            opaque,
            block([], Edge::Branch(2, 3)),
            block([Op::Init(0)], Edge::Goto(3)),
            block([], Edge::Return),
            block([Op::StorageLive(1), Op::StorageDead(1)], Edge::Return),
        ],
        2,
    );
    input.entry = 1;
    input.locals[1].scoped = true;
    let graph = analyze(validate(input).unwrap()).unwrap();
    let result = return_flags(&graph).unwrap();
    assert_eq!(
        result.writes,
        BTreeMap::from([(2, vec![write(0, 0, true)])])
    );
    assert_eq!(result.returns.keys().copied().collect::<Vec<_>>(), [3]);
    check_paths(&graph);
}

#[test]
fn thirty_reconverging_branches_with_one_conditional_owner_do_not_enumerate_paths() {
    let mut blocks = Vec::new();
    for _ in 0..30 {
        let id = blocks.len();
        blocks.push(block([], Edge::Branch(id + 1, id + 2)));
        blocks.push(block([], Edge::Goto(id + 2)));
    }
    let end = blocks.len();
    blocks[end - 1] = block([Op::Init(1)], Edge::Goto(end));
    blocks.push(block([], Edge::Return));
    let graph = checked(blocks);
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
    let result = equivalent_root_plan(&graph);
    assert_eq!(result.flags, BTreeSet::from([1]));
    assert_eq!(
        result.writes,
        BTreeMap::from([(end - 1, vec![write(0, 1, true)])])
    );
    assert!(!result.returns[&end][0].always_owned);
}
