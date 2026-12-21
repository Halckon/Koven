//! 全部返回路径的清理轨迹：每条完整路径的当前 owner 与事件顺序、路径前缀预算，以及不可达结构的校验。
#[path = "fixtures/scoped_loop.rs"]
mod scoped_loop;

use std::collections::BTreeMap;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use lang_frontend_kernel::cleanup::{ResourceId, dag_flags};
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{Argument, Edge, Input, Local, Mode, Op, Parameter, Root};
use scoped_loop::{SITE, block, loop_input};

fn both_reject(input: &Input, expected: Failure) {
    assert_eq!(trace::all_returns(input).unwrap_err(), expected);
    assert_eq!(dag_flags(input).unwrap_err(), expected);
}

fn call(local: usize) -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee: 0,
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

fn event(
    step: usize,
    statement: usize,
    owner: usize,
    init_index: usize,
    disposition: Disposition,
) -> Event {
    Event {
        step,
        statement,
        owner,
        instance: Instance {
            site: ResourceId {
                block: 1,
                init_index,
            },
            occurrence: 1,
        },
        disposition,
    }
}

#[test]
fn each_complete_path_preserves_current_owners_and_event_order_including_the_empty_arm() {
    let mut cfg = loop_input();
    cfg.locals.extend(vec![
        Local {
            ty: 0,
            mutable: false,
            scoped: false,
            root: Root::Owned
        };
        2
    ]);
    cfg.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Own,
    }]);
    cfg.blocks = vec![
        block([], Edge::Branch(1, 4)),
        block(
            [
                Op::StorageLive(0),
                Op::Init(0),
                Op::StorageLive(1),
                Op::Transfer { from: 0, to: 1 },
                Op::StorageDead(0),
                Op::Init(2),
                Op::Init(3),
                Op::Move(2),
                Op::Init(2),
            ],
            Edge::Branch(2, 3),
        ),
        block([Op::StorageDead(1)], Edge::Goto(4)),
        block([call(1), Op::StorageDead(1), Op::Move(2)], Edge::Goto(4)),
        block([], Edge::Return),
    ];
    let expected = BTreeMap::from([
        (vec![0, 4], vec![]),
        (
            vec![0, 1, 2, 4],
            vec![
                event(1, 7, 2, 5, Disposition::Move),
                event(2, 0, 1, 1, Disposition::StorageDead),
                event(3, 0, 3, 6, Disposition::Return),
                event(3, 0, 2, 8, Disposition::Return),
            ],
        ),
        (
            vec![0, 1, 3, 4],
            vec![
                event(1, 7, 2, 5, Disposition::Move),
                event(2, 0, 1, 1, Disposition::Own { argument: 0 }),
                event(2, 2, 2, 8, Disposition::Move),
                event(3, 0, 3, 6, Disposition::Return),
            ],
        ),
    ]);
    let actual = trace::all_returns(&cfg).unwrap();
    assert_eq!(actual, expected);
    let prepared = trace::Replay::new(&cfg).unwrap();
    for (path, events) in actual {
        assert_eq!(prepared.replay(&path).unwrap(), events);
        assert_eq!(trace::replay(&cfg, &path), Ok(events));
    }
    assert!(matches!(
        graph::validate(cfg),
        Err(Failure::Unsupported("DAG 返回清理不表示显式存储边界"))
    ));
}

#[test]
fn a_selected_loop_trace_remains_valid_while_enumeration_rejects_the_reachable_cycle() {
    let cfg = loop_input();
    assert_eq!(trace::replay(&cfg, &scoped_loop::path(0)), Ok(vec![]));
    both_reject(&cfg, Failure::Unsupported("reachable cycle"));
}

fn chain(len: usize) -> Input {
    let mut cfg = loop_input();
    cfg.blocks = (0..len)
        .map(|id| block([], Edge::Branch(id + 1, id + 1)))
        .collect();
    cfg.blocks[len - 1] = block([], Edge::Return);
    cfg
}

#[test]
fn equal_branch_targets_count_once_and_the_entry_and_return_both_count() {
    let cfg = chain(4096);
    let path = (0..4096).collect();
    assert_eq!(
        trace::all_returns(&cfg),
        Ok(BTreeMap::from([(path, vec![])]))
    );
    assert_eq!(
        trace::all_returns(&chain(4097)),
        Err(Failure::Unsupported(
            "cleanup exceeds the 4096 reachable path-prefix budget"
        ))
    );
}

#[test]
fn repeated_joins_charge_each_incoming_path_prefix_before_enumeration() {
    let mut cfg = loop_input();
    cfg.locals[0].scoped = false;
    cfg.blocks.clear();
    for split in (0..30).step_by(3) {
        let ops = if split == 0 {
            vec![Op::Init(0)]
        } else {
            vec![]
        };
        cfg.blocks.extend([
            block(ops, Edge::Branch(split + 1, split + 2)),
            block(
                [Op::StorageLive(1), Op::Init(1), Op::StorageDead(1)],
                Edge::Goto(split + 3),
            ),
            block([], Edge::Goto(split + 3)),
        ]);
    }
    cfg.blocks.push(block([], Edge::Return));
    let traces = trace::all_returns(&cfg).unwrap();
    assert_eq!(traces.len(), 1024);
    assert_eq!(traces.keys().map(Vec::len).sum::<usize>(), 21504);
    assert_eq!(traces.values().map(Vec::len).sum::<usize>(), 6144);
    cfg.blocks[30].edge = Edge::Branch(31, 32);
    cfg.blocks.extend([
        block([], Edge::Goto(33)),
        block([], Edge::Goto(33)),
        block([], Edge::Return),
    ]);
    assert_eq!(
        trace::all_returns(&cfg),
        Err(Failure::Unsupported(
            "cleanup exceeds the 4096 reachable path-prefix budget"
        ))
    );
    let plan = dag_flags(&cfg).unwrap();
    assert_eq!(plan.storage_ends.len(), 10);
    assert!(
        plan.storage_ends
            .values()
            .all(|slot| slot.always_owned && slot.owner == 1)
    );
    assert_eq!(plan.returns[&33][0].owner, 0);
    assert!(plan.flags.is_empty() && plan.writes.is_empty());
}

#[test]
fn unreachable_cycles_and_effects_are_ignored_but_unreachable_structure_is_validated() {
    let mut cfg = loop_input();
    cfg.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Inout,
    }]);
    cfg.blocks = vec![block([], Edge::Return), block([call(0)], Edge::Goto(1))];
    assert!(dag_flags(&cfg).unwrap().returns[&0].is_empty());
    assert_eq!(
        trace::all_returns(&cfg),
        Ok(BTreeMap::from([(vec![0], vec![])]))
    );
    cfg.blocks[1].edge = Edge::Goto(2);
    both_reject(&cfg, Failure::Invalid("invalid successor block"));
}

#[test]
fn a_sibling_opaque_call_blocks_the_whole_result_after_ownership_has_been_checked() {
    let mut cfg = loop_input();
    cfg.locals[0].scoped = false;
    cfg.locals[0].mutable = true;
    cfg.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Inout,
    }]);
    cfg.blocks = vec![
        block([], Edge::Branch(1, 2)),
        block([], Edge::Return),
        block([Op::Init(0), call(0)], Edge::Return),
    ];
    assert_eq!(trace::replay(&cfg, &[0, 1]), Ok(vec![]));
    both_reject(
        &cfg,
        Failure::Unsupported("opaque inout may replace a resource"),
    );
    cfg.blocks[1] = block([Op::Move(0)], Edge::Return);
    both_reject(
        &cfg,
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: SITE,
            conflict: None,
        },
    );
}

#[test]
fn ownership_failure_at_the_last_block_precedes_the_path_budget() {
    let mut cfg = chain(4097);
    cfg.blocks[4096] = block([Op::StorageDead(0)], Edge::Return);
    both_reject(&cfg, Failure::Invalid("局部的存储开闭状态不允许此操作"));
}
