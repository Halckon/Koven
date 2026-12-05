use super::return_flags::write;
use super::return_resources::resources;
use super::{INOUT, OWN, SITE, block, call, input_with_locals};
use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::{dag_flags, flow_flags, trace};
use koven_offline_kernel::input::{Argument, Edge, Op};
use std::collections::{BTreeMap, BTreeSet};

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
    let events = trace::replay(&input, &[0, 0, 0, 1]).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.instance.occurrence)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

#[test]
fn losing_occupancy_without_adding_an_origin_reaches_the_exit() {
    // 首次到达出口时持有入口实例。经过回边后为空，来源集合没有增长。
    let input = input_with_locals(
        vec![
            block([Op::Init(0)], Edge::Goto(1)),
            block([], Edge::Branch(2, 3)),
            block([], Edge::Return),
            block([Op::ReplaceFresh(0), call(OWN, 0)], Edge::Goto(1)),
        ],
        1,
    );
    let plan = flow_flags(&input).unwrap();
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
}

#[test]
fn nonreturning_loop_still_cleans_each_reopened_slot_and_the_previous_iterations_owner() {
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
                        },
                        to: 0,
                    },
                    Op::ReplaceFrom {
                        source: Argument {
                            local: 0,
                            span: SITE,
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
