//! 确定性种子生成的 `lang-frontend-kernel` CFG 差分与运行时标志机模拟验证。
//!
//! 无外部依赖（内建 xorshift64 伪随机），在数百个多块 DAG 与带环 CFG 上系统核验：
//! 1. `ownership::check_flow` 与 `ownership::check_dag` 在 DAG 上的接受/拒绝一致；
//! 2. `cleanup::dag_flags` 与 `cleanup::flow_flags` 在合法 DAG 上的完整产物逐字段相等；
//! 3. 沿 `trace::all_returns` 的每条完整路径执行 `FlowFlagPlan` 运行时布尔标志机，
//!    所有 `Overwrite` / `StorageDead` / `Return` 触发的 `LexicalResource` 析构序列
//!    与 `trace` 逐事件完全一致，且 `OwnerResources.origins` 覆盖实际 `ResourceId`；
//! 4. 在接受的带环 CFG 上，跨 `0..=3` 与 `9` 轮循环执行 `flow_flags` 标志机，
//!    与 `trace::Replay` 逐事件一致。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event};
use lang_frontend_kernel::cleanup::{self, OwnerResources, ResourceId};
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership;

const SITE: Span = Span { start: 1, end: 2 };

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }

    fn coin(&mut self, numerator: usize, denominator: usize) -> bool {
        self.gen_range(denominator) < numerator
    }
}

fn stmt(op: Op) -> Statement {
    Statement { op, span: SITE }
}

fn block(ops: Vec<Op>, edge: Edge) -> Block {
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

fn gen_dag(rng: &mut Rng, mixed_pure: bool) -> Input {
    let types = if mixed_pure {
        vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly]
    } else {
        vec![TypeClass::LexicalResource]
    };
    let num_locals = 2 + rng.gen_range(2); // 2 or 3 locals
    let locals: Vec<Local> = (0..num_locals)
        .map(|_| Local {
            ty: if mixed_pure && rng.coin(1, 3) { 1 } else { 0 },
            mutable: true,
            scoped: false,
            root: Root::Owned,
        })
        .collect();
    let callees: Vec<Vec<Parameter>> = types
        .iter()
        .enumerate()
        .flat_map(|(ty, _)| {
            [
                vec![Parameter {
                    ty,
                    mode: Mode::Own,
                }],
                vec![Parameter {
                    ty,
                    mode: Mode::Shared,
                }],
            ]
        })
        .collect();

    let num_blocks = 3 + rng.gen_range(4); // 3..=6 blocks
    let mut blocks = Vec::with_capacity(num_blocks);

    for id in 0..num_blocks {
        let num_ops = rng.gen_range(4);
        let mut ops = Vec::with_capacity(num_ops);
        for _ in 0..num_ops {
            let l = rng.gen_range(num_locals);
            let l_ty = locals[l].ty;
            let op = match rng.gen_range(6) {
                0 => Op::Init(l),
                1 => Op::Move(l),
                2 => Op::ReplaceFresh(l),
                3 => {
                    let same_ty: Vec<usize> = (0..num_locals)
                        .filter(|&k| locals[k].ty == l_ty && k != l)
                        .collect();
                    if let Some(&src) = same_ty.first() {
                        Op::Transfer { from: src, to: l }
                    } else {
                        Op::Init(l)
                    }
                }
                4 => {
                    let same_ty: Vec<usize> =
                        (0..num_locals).filter(|&k| locals[k].ty == l_ty).collect();
                    let src = same_ty[rng.gen_range(same_ty.len())];
                    Op::ReplaceFrom {
                        source: arg(src),
                        to: l,
                    }
                }
                _ => {
                    let callee = l_ty * 2 + rng.gen_range(2);
                    Op::CallUnit {
                        reserved_receiver: false,
                        callee,
                        arguments: vec![arg(l)],
                    }
                }
            };
            ops.push(op);
        }

        let edge = if id + 1 == num_blocks {
            Edge::Return
        } else if id + 2 == num_blocks || rng.coin(1, 3) {
            Edge::Goto(id + 1 + rng.gen_range(num_blocks - id - 1))
        } else {
            let a = id + 1 + rng.gen_range(num_blocks - id - 1);
            let b = id + 1 + rng.gen_range(num_blocks - id - 1);
            Edge::Branch(a, b)
        };
        blocks.push(block(ops, edge));
    }

    Input {
        source_len: 2,
        types,
        locals,
        callees,
        entry: 0,
        blocks,
    }
}

/// 沿指定路径执行 `FlowFlagPlan` 运行时布尔标志机，返回触发的词法析构记录：
/// `(step, statement_or_len, disposition_kind, owner)`。
/// 并且校验每个触发点对应的 `OwnerResources.origins` 均包含 trace 中的真实 `ResourceId`。
fn simulate_flag_plan(
    input: &Input,
    plan: &cleanup::FlowFlagPlan,
    path: &[usize],
    trace_events: &[Event],
) {
    let mut flags: BTreeMap<usize, bool> = plan.flags.iter().map(|&owner| (owner, false)).collect();
    let should_drop = |slot: &OwnerResources, flags: &BTreeMap<usize, bool>| -> bool {
        slot.always_owned || flags[&slot.owner]
    };

    let mut fired_drops: Vec<(usize, usize, bool, usize)> = Vec::new();
    let mut origin_map: BTreeMap<(usize, usize, usize), &OwnerResources> = BTreeMap::new();

    for (step, &block_id) in path.iter().enumerate() {
        let block_writes = plan.writes.get(&block_id).map(Vec::as_slice).unwrap_or(&[]);
        let mut write_idx = 0usize;

        for statement in 0..input.blocks[block_id].statements.len() {
            if let Some(slot) = plan.overwrites.get(&(block_id, statement))
                && should_drop(slot, &flags)
            {
                fired_drops.push((step, statement, false, slot.owner));
                origin_map.insert((step, statement, slot.owner), slot);
            }
            if let Some(slot) = plan.storage_ends.get(&(block_id, statement))
                && should_drop(slot, &flags)
            {
                fired_drops.push((step, statement, true, slot.owner));
                origin_map.insert((step, statement, slot.owner), slot);
            }
            while write_idx < block_writes.len() && block_writes[write_idx].statement == statement {
                let w = block_writes[write_idx];
                flags.insert(w.owner, w.owned);
                write_idx += 1;
            }
        }
        assert_eq!(write_idx, block_writes.len());
    }

    let last_step = path.len() - 1;
    let last_block = path[last_step];
    let ret_stmt = input.blocks[last_block].statements.len();
    let mut fired_returns: Vec<usize> = Vec::new();
    if let Some(slots) = plan.returns.get(&last_block) {
        for slot in slots {
            if should_drop(slot, &flags) {
                fired_returns.push(slot.owner);
                origin_map.insert((last_step, ret_stmt, slot.owner), slot);
            }
        }
    }

    let expected_drops: Vec<(usize, usize, bool, usize)> = trace_events
        .iter()
        .filter_map(|e| match e.disposition {
            Disposition::Overwrite => Some((e.step, e.statement, false, e.owner)),
            Disposition::StorageDead => Some((e.step, e.statement, true, e.owner)),
            _ => None,
        })
        .collect();
    assert_eq!(
        fired_drops, expected_drops,
        "flag plan overwrite/storage_end mismatch on path {path:?}"
    );

    let expected_returns: Vec<usize> = trace_events
        .iter()
        .filter(|e| e.disposition == Disposition::Return)
        .map(|e| e.owner)
        .collect();
    assert_eq!(
        fired_returns, expected_returns,
        "flag plan return drops mismatch on path {path:?}"
    );

    // 校验每个被触发析构的真实静态构造点均在对应 OwnerResources.origins 中。
    for ev in trace_events {
        if matches!(
            ev.disposition,
            Disposition::Overwrite | Disposition::StorageDead | Disposition::Return
        ) {
            let slot = origin_map[&(ev.step, ev.statement, ev.owner)];
            assert!(
                slot.origins.contains(&ev.instance.site),
                "missing origin {:?} in {:?} on path {path:?}",
                ev.instance.site,
                slot.origins
            );
        }
    }
}

#[test]
fn seeded_dags_agree_across_check_dag_check_flow_flags_and_trace_simulation() {
    let mut rng = Rng(0x2026_1220_599C_1125);
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut total_paths = 0usize;

    for i in 0..800 {
        let mixed_pure = i % 2 == 1;
        let input = gen_dag(&mut rng, mixed_pure);

        let flow_res = ownership::check_flow(input.clone());
        let dag_flags_res = cleanup::dag_flags(&input);
        let flow_flags_res = cleanup::flow_flags(&input);
        assert_eq!(
            flow_res.is_ok(),
            dag_flags_res.is_ok(),
            "check_flow vs dag_flags mismatch on seed case {i}: flow={flow_res:?}, dag_flags={dag_flags_res:?}"
        );
        assert_eq!(
            dag_flags_res, flow_flags_res,
            "dag_flags vs flow_flags mismatch on seed case {i}"
        );

        if !mixed_pure {
            let analyze_res = graph::validate(input.clone()).and_then(ownership::analyze);
            assert_eq!(
                analyze_res.is_ok(),
                flow_res.is_ok(),
                "analyze vs check_flow mismatch on lexical seed case {i}: flow={flow_res:?}"
            );
            if let (Ok(checked), Ok(dag_plan)) = (analyze_res, &dag_flags_res) {
                let summary = cleanup::return_resources(&checked).unwrap();
                assert_eq!(summary, dag_plan.returns);
            }
        }

        if let Ok(dag_plan) = dag_flags_res {
            accepted += 1;
            let traces = trace::all_returns(&input).expect("accepted DAG must enumerate returns");
            for (path, events) in &traces {
                simulate_flag_plan(&input, &dag_plan, path, events);
                total_paths += 1;
            }
        } else {
            rejected += 1;
        }
    }

    assert!(
        accepted >= 40 && rejected >= 100 && total_paths >= 60,
        "unexpected distribution: accepted={accepted} rejected={rejected} total_paths={total_paths}"
    );
}

#[test]
fn cyclic_scoped_cfgs_flag_simulation_matches_replay_across_iterations() {
    let mut rng = Rng(0xC1C1_1C00_1125_2026);
    let mut accepted = 0usize;

    for _ in 0..200 {
        let do_replace = rng.coin(1, 2);
        let do_move = rng.coin(1, 2);
        let do_init_before_exit = rng.coin(1, 2);
        let mut body_ops = vec![Op::StorageLive(0), Op::Init(0)];
        if do_replace {
            body_ops.push(Op::ReplaceFresh(0));
        }
        if do_move {
            body_ops.push(Op::Move(0));
            if do_init_before_exit {
                body_ops.push(Op::Init(0));
            }
        }
        body_ops.push(Op::StorageDead(0));

        // 额外加一个跨循环的共享/条件持有槽 local 1（无 StorageLive/Dead，在入口条件 Init）。
        let init_l1_on_entry = rng.coin(1, 2);
        let entry_ops = if init_l1_on_entry {
            vec![Op::Init(1)]
        } else {
            vec![]
        };

        let input = Input {
            source_len: 2,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: true,
                    root: Root::Owned,
                },
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: false,
                    root: Root::Owned,
                },
            ],
            callees: vec![],
            entry: 0,
            blocks: vec![
                block(entry_ops, Edge::Branch(1, 2)),
                block(body_ops, Edge::Branch(1, 2)),
                block(vec![], Edge::Return),
            ],
        };

        if ownership::check_flow(input.clone()).is_ok() {
            accepted += 1;
            let plan = cleanup::flow_flags(&input).expect("accepted loop must build flow_flags");
            let replay = trace::Replay::new(&input).expect("accepted loop must build Replay");
            for iterations in [0usize, 1, 2, 3, 9] {
                let mut path = vec![0];
                path.extend(std::iter::repeat_n(1, iterations));
                path.push(2);
                let events = replay.replay(&path).unwrap();
                simulate_flag_plan(&input, &plan, &path, &events);
                let mut disposed = BTreeSet::<(ResourceId, usize)>::new();
                for ev in &events {
                    assert!(disposed.insert((ev.instance.site, ev.instance.occurrence)));
                }
                assert_eq!(disposed.len(), events.len());
            }
        }
    }

    assert!(accepted >= 100, "too few accepted loops: {accepted}");
}
