//! 离线所有权内核 T2 / T5 / T6 Rust 有界穷举对照测试。
//! 对应 docs/proposals/offline-kernel-formal-verification.md (F-1 / F-3 / F-4)。

use lang_frontend_kernel::cleanup::{self, FlagWrite, ReturnFlagPlan, trace};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow};
use std::collections::BTreeMap;

const SITE: Span = Span { start: 1, end: 2 };

fn mk_stmt(op: Op, pos: usize) -> Statement {
    Statement {
        op,
        span: Span {
            start: pos,
            end: pos + 1,
        },
    }
}

fn mk_block(ops: Vec<Op>, edge: Edge, base_pos: usize) -> Block {
    let statements = ops
        .into_iter()
        .enumerate()
        .map(|(i, op)| mk_stmt(op, base_pos + i * 2))
        .collect();
    Block {
        statements,
        edge,
        span: SITE,
    }
}

fn mk_input(local_count: usize, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 1000,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: true,
                scoped: false,
                root: Root::Owned,
            };
            local_count
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

/// 沿一条具体返回路径完整模拟 `ReturnFlagPlan`：
/// 1. 在每条语句处先按旧标志判断是否触发 `plan.overwrites` 中的覆盖析构；
/// 2. 再按语句顺序应用该语句对应的 `FlagWrite`；
/// 3. 在出口块按 `plan.returns` 逆声明序执行出口析构。
///
/// 返回 `(overwrite_drops: Vec<(step, statement, owner)>, return_drops: Vec<owner>)`。
fn simulate_flag_plan_full(
    input: &Input,
    plan: &ReturnFlagPlan,
    path: &[usize],
) -> (Vec<(usize, usize, usize)>, Vec<usize>) {
    let mut flags: BTreeMap<usize, bool> = plan.flags.iter().map(|&id| (id, false)).collect();
    let mut overwrite_drops = Vec::new();

    for (step, &block_id) in path.iter().enumerate() {
        let stmt_count = input.blocks[block_id].statements.len();
        let writes = plan.writes.get(&block_id);
        for stmt_idx in 0..stmt_count {
            // 1. 语句提交前先按旧标志决定是否执行覆盖析构
            if let Some(ow) = plan.overwrites.get(&(block_id, stmt_idx)) {
                let should_drop = if ow.always_owned {
                    true
                } else {
                    *flags.get(&ow.owner).unwrap_or_else(|| {
                        panic!(
                            "overwrite site ({block_id}, {stmt_idx}) reads undeclared flag for owner {}",
                            ow.owner
                        )
                    })
                };
                if should_drop {
                    overwrite_drops.push((step, stmt_idx, ow.owner));
                }
            }
            // 2. 应用该语句完成后的标志写入（严禁写入未在 plan.flags 声明的标志）
            if let Some(block_writes) = writes {
                for &FlagWrite {
                    statement,
                    owner,
                    owned,
                } in block_writes
                {
                    if statement == stmt_idx {
                        let slot = flags.get_mut(&owner).unwrap_or_else(|| {
                            panic!(
                                "FlagWrite at ({block_id}, {stmt_idx}) targets undeclared flag for owner {owner}"
                            )
                        });
                        *slot = owned;
                    }
                }
            }
        }
    }

    let exit_block = *path.last().expect("non-empty return path");
    let mut return_drops = Vec::new();
    if let Some(entries) = plan.returns.get(&exit_block) {
        for entry in entries {
            let should_drop = if entry.always_owned {
                true
            } else {
                *flags.get(&entry.owner).unwrap_or_else(|| {
                    panic!(
                        "return site at block {exit_block} reads undeclared flag for owner {}",
                        entry.owner
                    )
                })
            };
            if should_drop {
                return_drops.push(entry.owner);
            }
        }
    }
    (overwrite_drops, return_drops)
}

/// T6 + T5 有界穷举：在所有 4 块菱形 DAG（2 槽，含 `ReplaceFresh` 覆盖赋值）上，
/// 核对 `return_flags` 模拟的**覆盖析构动作**与 `trace::all_returns` 完全一致、
/// **出口析构序列**与 `cleanup::plan` 全路径枚举完全一致，
/// 同时校验 T5 的 `always_owned` 与来源集合包含不变量。
#[test]
fn t5_and_t6_diamond_dag_flag_plan_matches_full_path_enumeration() {
    let ops_pool: Vec<Vec<Op>> = vec![
        vec![],
        vec![Op::Init(0)],
        vec![Op::Init(1)],
        vec![Op::Init(0), Op::Init(1)],
        vec![Op::Move(0)],
        vec![Op::Move(1)],
        vec![Op::ReplaceFresh(0)],
        vec![Op::Transfer { from: 0, to: 1 }],
        vec![Op::Transfer { from: 1, to: 0 }],
    ];

    let mut checked_dags = 0usize;
    let mut checked_paths = 0usize;
    let mut checked_overwrites = 0usize;

    // 4-block diamond: 0 -> (1, 2) -> 3 (Return)
    for b0 in &[vec![], vec![Op::Init(0)], vec![Op::Init(0), Op::Init(1)]] {
        for b1 in &ops_pool {
            for b2 in &ops_pool {
                for b3 in &[vec![], vec![Op::Move(0)], vec![Op::ReplaceFresh(0)]] {
                    let input = mk_input(
                        2,
                        vec![
                            mk_block(b0.clone(), Edge::Branch(1, 2), 10),
                            mk_block(b1.clone(), Edge::Goto(3), 100),
                            mk_block(b2.clone(), Edge::Goto(3), 200),
                            mk_block(b3.clone(), Edge::Return, 300),
                        ],
                    );
                    let Ok(valid) = validate(input.clone()) else {
                        continue;
                    };
                    let Ok(checked) = analyze(valid) else {
                        continue;
                    };

                    let full_plan = cleanup::plan(&checked).expect("small DAG within budget");
                    let full_traces =
                        trace::all_returns(&input).expect("trace::all_returns succeeds");
                    let flag_plan = cleanup::return_flags(&checked).expect("flag plan succeeds");
                    let res_summary =
                        cleanup::return_resources(&checked).expect("return_resources succeeds");
                    checked_dags += 1;

                    // T6: exact overwrite drops AND exit owner drop sequence on every concrete path
                    for (path, actions) in &full_plan {
                        let expected_owners: Vec<usize> = actions.iter().map(|a| a.owner).collect();
                        let expected_overwrites: Vec<(usize, usize, usize)> = full_traces[path]
                            .iter()
                            .filter(|ev| ev.disposition == trace::Disposition::Overwrite)
                            .map(|ev| (ev.step, ev.statement, ev.owner))
                            .collect();
                        let (actual_overwrites, actual_owners) =
                            simulate_flag_plan_full(&input, &flag_plan, path);
                        assert_eq!(
                            actual_overwrites, expected_overwrites,
                            "T6 overwrite mismatch on path {path:?} for b0={b0:?}, b1={b1:?}, b2={b2:?}, b3={b3:?}"
                        );
                        assert_eq!(
                            actual_owners, expected_owners,
                            "T6 return mismatch on path {path:?} for b0={b0:?}, b1={b1:?}, b2={b2:?}, b3={b3:?}"
                        );
                        checked_overwrites += expected_overwrites.len();
                        checked_paths += 1;
                    }

                    // T5: every concrete resource at exit block 3 must appear in return_resources,
                    // and always_owned == true iff owned on ALL paths reaching block 3.
                    let exit_entries = res_summary.get(&3).cloned().unwrap_or_default();
                    for entry in &exit_entries {
                        let owned_on_all = full_plan
                            .values()
                            .all(|acts| acts.iter().any(|a| a.owner == entry.owner));
                        assert_eq!(
                            entry.always_owned, owned_on_all,
                            "T5 always_owned mismatch for owner {}",
                            entry.owner
                        );
                        let needs_flag = !entry.always_owned
                            || flag_plan
                                .overwrites
                                .values()
                                .any(|o| o.owner == entry.owner && !o.always_owned);
                        assert_eq!(
                            needs_flag,
                            flag_plan.flags.contains(&entry.owner),
                            "T5 flag membership mismatch for owner {}",
                            entry.owner
                        );
                    }
                    for actions in full_plan.values() {
                        for act in actions {
                            let entry = exit_entries
                                .iter()
                                .find(|e| e.owner == act.owner)
                                .expect("T5: concrete owner missing from origin summary");
                            assert!(
                                entry.origins.contains(&act.resource),
                                "T5: concrete resource {:?} missing from summary {:?}",
                                act.resource,
                                entry.origins
                            );
                        }
                    }
                }
            }
        }
    }

    assert!(
        checked_dags >= 80 && checked_paths >= 160 && checked_overwrites >= 40,
        "expected rich DAG & overwrite coverage, got {checked_dags} DAGs / {checked_paths} paths / {checked_overwrites} overwrites"
    );
}

/// T6 扩展：5 块嵌套分支 + 3 槽（含局部移交、覆盖赋值与多出口）全路径覆盖 + 出口对照。
#[test]
fn t6_five_block_three_slot_multi_exit_flag_plan_matches_full_enumeration() {
    let branch_ops: Vec<Vec<Op>> = vec![
        vec![],
        vec![Op::Init(1)],
        vec![Op::Move(0)],
        vec![Op::Transfer { from: 0, to: 2 }],
        vec![Op::ReplaceFresh(0)],
    ];

    let mut checked_dags = 0usize;
    let mut checked_overwrites = 0usize;
    for b1 in &branch_ops {
        for b2 in &branch_ops {
            for b3 in &branch_ops {
                // 0 -> (1, 2); 1 -> (3, 4); 2 -> 4; 3 -> Return; 4 -> Return
                let input = mk_input(
                    3,
                    vec![
                        mk_block(vec![Op::Init(0)], Edge::Branch(1, 2), 10),
                        mk_block(b1.clone(), Edge::Branch(3, 4), 100),
                        mk_block(b2.clone(), Edge::Goto(4), 200),
                        mk_block(b3.clone(), Edge::Return, 300),
                        mk_block(vec![], Edge::Return, 400),
                    ],
                );
                let Ok(valid) = validate(input.clone()) else {
                    continue;
                };
                let Ok(checked) = analyze(valid) else {
                    continue;
                };
                let full_plan = cleanup::plan(&checked).unwrap();
                let full_traces = trace::all_returns(&input).unwrap();
                let flag_plan = cleanup::return_flags(&checked).unwrap();
                checked_dags += 1;

                for (path, actions) in &full_plan {
                    let expected_owners: Vec<usize> = actions.iter().map(|a| a.owner).collect();
                    let expected_overwrites: Vec<(usize, usize, usize)> = full_traces[path]
                        .iter()
                        .filter(|ev| ev.disposition == trace::Disposition::Overwrite)
                        .map(|ev| (ev.step, ev.statement, ev.owner))
                        .collect();
                    let (actual_overwrites, actual_owners) =
                        simulate_flag_plan_full(&input, &flag_plan, path);
                    assert_eq!(
                        actual_overwrites, expected_overwrites,
                        "T6 5-block overwrite mismatch on path {path:?}"
                    );
                    assert_eq!(
                        actual_owners, expected_owners,
                        "T6 5-block return mismatch on path {path:?}"
                    );
                    checked_overwrites += expected_overwrites.len();
                }
            }
        }
    }
    assert!(
        checked_dags >= 20 && checked_overwrites >= 10,
        "expected >= 20 valid 5-block 3-slot DAGs with overwrites, got {checked_dags} DAGs / {checked_overwrites} overwrites"
    );
}

/// 循环 CFG 一致性对照：`check_flow` 与 `flow_flags` 在带回边循环图上 verdict 一致。
/// 实际工作表转移次数 `<= B * (1 + 2 * S)` 的 T2 实测见 `ownership::tests::t2_worklist_transfer_count_respects_b_times_1_plus_2s_bound`。
#[test]
fn cyclic_cfg_check_flow_and_flow_flags_verdicts_agree() {
    let body_ops: Vec<Vec<Op>> = vec![
        vec![],
        vec![Op::Init(0)],
        vec![Op::Move(0)],
        vec![Op::ReplaceFresh(0)],
        vec![Op::Init(1)],
        vec![Op::Move(1)],
        vec![Op::Transfer { from: 0, to: 1 }],
        vec![Op::Transfer { from: 1, to: 0 }],
    ];

    let mut total_tested = 0usize;
    let mut accepted = 0usize;

    // Loop shape: 0 (header) -> (1 body, 2 exit); 1 -> (0 back-edge, 2 exit); 2 -> Return
    for h_op in &[vec![], vec![Op::Init(0)]] {
        for b_op in &body_ops {
            for e_op in &[vec![], vec![Op::Move(0)], vec![Op::ReplaceFresh(0)]] {
                let input = mk_input(
                    2,
                    vec![
                        mk_block(h_op.clone(), Edge::Branch(1, 2), 10),
                        mk_block(b_op.clone(), Edge::Branch(0, 2), 100),
                        mk_block(e_op.clone(), Edge::Return, 200),
                    ],
                );
                let flow_res = check_flow(input.clone());
                let flags_res = cleanup::flow_flags(&input);
                total_tested += 1;

                if flow_res.is_ok() {
                    accepted += 1;
                    assert!(
                        flags_res.is_ok(),
                        "flow_flags failed on check_flow-accepted cyclic CFG: {flags_res:?}"
                    );
                } else {
                    assert!(
                        flags_res.is_err(),
                        "flow_flags accepted check_flow-rejected cyclic CFG"
                    );
                }
            }
        }
    }

    assert_eq!(total_tested, 2 * body_ops.len() * 3);
    assert!(accepted >= 5, "expected valid cyclic CFGs, got {accepted}");
}

type DropSite = (usize, usize, usize);

/// 沿一条具体返回路径完整模拟 `FlowFlagPlan`（覆盖 `overwrites`、`storage_ends`、`returns` 三类清理点）。
fn simulate_flow_flag_plan_full(
    input: &Input,
    plan: &cleanup::FlowFlagPlan,
    path: &[usize],
) -> (Vec<DropSite>, Vec<DropSite>, Vec<usize>) {
    let mut flags: BTreeMap<usize, bool> = plan.flags.iter().map(|&id| (id, false)).collect();
    let mut overwrite_drops = Vec::new();
    let mut storage_end_drops = Vec::new();

    for (step, &block_id) in path.iter().enumerate() {
        let stmt_count = input.blocks[block_id].statements.len();
        let writes = plan.writes.get(&block_id);
        for stmt_idx in 0..stmt_count {
            if let Some(ow) = plan.overwrites.get(&(block_id, stmt_idx)) {
                let should_drop = if ow.always_owned {
                    true
                } else {
                    *flags.get(&ow.owner).unwrap_or_else(|| {
                        panic!(
                            "flow overwrite site ({block_id}, {stmt_idx}) reads undeclared flag for owner {}",
                            ow.owner
                        )
                    })
                };
                if should_drop {
                    overwrite_drops.push((step, stmt_idx, ow.owner));
                }
            }
            if let Some(sd) = plan.storage_ends.get(&(block_id, stmt_idx)) {
                let should_drop = if sd.always_owned {
                    true
                } else {
                    *flags.get(&sd.owner).unwrap_or_else(|| {
                        panic!(
                            "flow storage_end site ({block_id}, {stmt_idx}) reads undeclared flag for owner {}",
                            sd.owner
                        )
                    })
                };
                if should_drop {
                    storage_end_drops.push((step, stmt_idx, sd.owner));
                }
            }
            if let Some(block_writes) = writes {
                for &FlagWrite {
                    statement,
                    owner,
                    owned,
                } in block_writes
                {
                    if statement == stmt_idx {
                        let slot = flags.get_mut(&owner).unwrap_or_else(|| {
                            panic!(
                                "flow FlagWrite at ({block_id}, {stmt_idx}) targets undeclared flag for owner {owner}"
                            )
                        });
                        *slot = owned;
                    }
                }
            }
        }
    }

    let exit_block = *path.last().expect("non-empty return path");
    let mut return_drops = Vec::new();
    if let Some(entries) = plan.returns.get(&exit_block) {
        for entry in entries {
            let should_drop = if entry.always_owned {
                true
            } else {
                *flags.get(&entry.owner).unwrap_or_else(|| {
                    panic!(
                        "flow return site at block {exit_block} reads undeclared flag for owner {}",
                        entry.owner
                    )
                })
            };
            if should_drop {
                return_drops.push(entry.owner);
            }
        }
    }
    (overwrite_drops, storage_end_drops, return_drops)
}

/// T6 显式存储寿命扩展：在含 `StorageLive` / `StorageDead` 的 4 块 2 槽菱形 DAG 上，
/// 核对 `cleanup::dag_flags` 模拟的 `Overwrite`、`StorageDead`、`Return` 三类动作
/// 与 `trace::all_returns` 逐路径完全一致。
#[test]
fn t6_scoped_storage_dag_flags_matches_trace_all_returns() {
    let branch_ops: Vec<Vec<Op>> = vec![
        vec![],
        vec![Op::Init(1)],
        vec![Op::Move(0)],
        vec![Op::ReplaceFresh(0)],
        vec![Op::Init(1), Op::Move(1)],
        vec![Op::Init(1), Op::ReplaceFresh(1)],
    ];

    let mut checked_dags = 0usize;
    let mut checked_storage_ends = 0usize;
    let mut checked_overwrites = 0usize;

    // local 0: root mutable; local 1: explicit scoped mutable
    for b1 in &branch_ops {
        for b2 in &branch_ops {
            let input = Input {
                source_len: 1000,
                types: vec![TypeClass::LexicalResource],
                locals: vec![
                    Local {
                        ty: 0,
                        mutable: true,
                        scoped: false,
                        root: Root::Owned,
                    },
                    Local {
                        ty: 0,
                        mutable: true,
                        scoped: true,
                        root: Root::Owned,
                    },
                ],
                callees: vec![],
                entry: 0,
                blocks: vec![
                    mk_block(
                        vec![Op::Init(0), Op::StorageLive(1)],
                        Edge::Branch(1, 2),
                        10,
                    ),
                    mk_block(b1.clone(), Edge::Goto(3), 100),
                    mk_block(b2.clone(), Edge::Goto(3), 200),
                    mk_block(vec![Op::StorageDead(1)], Edge::Return, 300),
                ],
            };
            let Ok(flag_plan) = cleanup::dag_flags(&input) else {
                continue;
            };
            let full_traces = trace::all_returns(&input).expect("trace::all_returns succeeds");
            checked_dags += 1;

            for (path, events) in &full_traces {
                let expected_overwrites: Vec<(usize, usize, usize)> = events
                    .iter()
                    .filter(|ev| ev.disposition == trace::Disposition::Overwrite)
                    .map(|ev| (ev.step, ev.statement, ev.owner))
                    .collect();
                let expected_storage_ends: Vec<(usize, usize, usize)> = events
                    .iter()
                    .filter(|ev| ev.disposition == trace::Disposition::StorageDead)
                    .map(|ev| (ev.step, ev.statement, ev.owner))
                    .collect();
                let expected_returns: Vec<usize> = events
                    .iter()
                    .filter(|ev| ev.disposition == trace::Disposition::Return)
                    .map(|ev| ev.owner)
                    .collect();

                let (actual_overwrites, actual_storage_ends, actual_returns) =
                    simulate_flow_flag_plan_full(&input, &flag_plan, path);
                assert_eq!(
                    actual_overwrites, expected_overwrites,
                    "T6 scoped overwrite mismatch on path {path:?}"
                );
                assert_eq!(
                    actual_storage_ends, expected_storage_ends,
                    "T6 scoped storage_end mismatch on path {path:?}"
                );
                assert_eq!(
                    actual_returns, expected_returns,
                    "T6 scoped return mismatch on path {path:?}"
                );
                checked_overwrites += expected_overwrites.len();
                checked_storage_ends += expected_storage_ends.len();
            }
        }
    }

    assert!(
        checked_dags >= 20 && checked_storage_ends >= 20 && checked_overwrites >= 10,
        "expected rich scoped-storage coverage, got {checked_dags} DAGs / {checked_storage_ends} storage_ends / {checked_overwrites} overwrites"
    );
}

/// T6 `ReplaceFrom` 扩展：在含跨槽赋值与同槽自赋值（`source == to`）的菱形 DAG 上，
/// 核对 `cleanup::return_flags` 的 `Overwrite` 与 `Return` 动作与 `trace::all_returns` 逐路径一致。
#[test]
fn t6_replace_from_and_self_assign_flag_plan_matches_trace_all_returns() {
    let mk_replace = |src: usize, dst: usize, pos: usize| Op::ReplaceFrom {
        source: lang_frontend_kernel::input::Argument {
            local: src,
            span: Span {
                start: pos,
                end: pos + 1,
            },
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        to: dst,
    };

    let mut checked_dags = 0usize;
    let mut checked_overwrites = 0usize;

    // 0: Init(0), optional Init(1) -> Branch(1, 2) -> 3 (ReplaceFrom) -> Return
    let b0_pool = [vec![Op::Init(0)], vec![Op::Init(0), Op::Init(1)]];
    let branch_pool = [vec![], vec![Op::Init(1)], vec![Op::Move(1)]];
    let b3_pool = [
        vec![mk_replace(0, 1, 300)], // cross-slot replace (target may be owned or empty)
        vec![mk_replace(0, 0, 300)], // self-assignment (must NOT drop slot 0)
    ];

    for b0 in &b0_pool {
        for b1 in &branch_pool {
            for b2 in &branch_pool {
                for b3 in &b3_pool {
                    let input = mk_input(
                        2,
                        vec![
                            mk_block(b0.clone(), Edge::Branch(1, 2), 10),
                            mk_block(b1.clone(), Edge::Goto(3), 100),
                            mk_block(b2.clone(), Edge::Goto(3), 200),
                            mk_block(b3.clone(), Edge::Return, 300),
                        ],
                    );
                    let Ok(valid) = validate(input.clone()) else {
                        continue;
                    };
                    let Ok(checked) = analyze(valid) else {
                        continue;
                    };
                    let full_plan = cleanup::plan(&checked).unwrap();
                    let full_traces = trace::all_returns(&input).unwrap();
                    let flag_plan = cleanup::return_flags(&checked).unwrap();
                    checked_dags += 1;

                    for (path, actions) in &full_plan {
                        let expected_owners: Vec<usize> = actions.iter().map(|a| a.owner).collect();
                        let expected_overwrites: Vec<(usize, usize, usize)> = full_traces[path]
                            .iter()
                            .filter(|ev| ev.disposition == trace::Disposition::Overwrite)
                            .map(|ev| (ev.step, ev.statement, ev.owner))
                            .collect();
                        let (actual_overwrites, actual_owners) =
                            simulate_flag_plan_full(&input, &flag_plan, path);
                        assert_eq!(
                            actual_overwrites, expected_overwrites,
                            "T6 ReplaceFrom overwrite mismatch on path {path:?}"
                        );
                        assert_eq!(
                            actual_owners, expected_owners,
                            "T6 ReplaceFrom return mismatch on path {path:?}"
                        );
                        checked_overwrites += expected_overwrites.len();
                    }
                }
            }
        }
    }

    assert!(
        checked_dags >= 10 && checked_overwrites >= 6,
        "expected ReplaceFrom DAG & overwrite coverage, got {checked_dags} DAGs / {checked_overwrites} overwrites"
    );
}

/// T6 循环回边扩展：在带回边的 3 块 2 槽（含显式 `StorageLive` / `StorageDead` / `ReplaceFresh`）循环 CFG 上，
/// 对 0 轮（`[0, 2]`）、1 轮（`[0, 1, 0, 2]`）与 2 轮（`[0, 1, 0, 1, 0, 2]`）展开轨迹，
/// 核对 `cleanup::flow_flags` 模拟的 `Overwrite`、`StorageDead`、`Return` 三类动作
/// 与 `cleanup::trace::replay` 逐事件完全一致。
#[test]
fn t6_cyclic_flow_flags_matches_trace_replay_for_zero_one_two_iterations() {
    let mk_replace = |src: usize, dst: usize, pos: usize| Op::ReplaceFrom {
        source: lang_frontend_kernel::input::Argument {
            local: src,
            span: Span {
                start: pos,
                end: pos + 1,
            },
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        to: dst,
    };
    let header_ops: Vec<Vec<Op>> = vec![vec![], vec![Op::Init(0)], vec![Op::ReplaceFresh(0)]];
    let body_ops: Vec<Vec<Op>> = vec![
        vec![],
        vec![Op::Move(0)],
        vec![Op::ReplaceFresh(0)],
        vec![Op::StorageLive(1), Op::Init(1), Op::StorageDead(1)],
        vec![Op::StorageLive(1), Op::ReplaceFresh(1), Op::StorageDead(1)],
        vec![
            Op::StorageLive(1),
            Op::Transfer { from: 0, to: 1 },
            Op::StorageDead(1),
        ],
        vec![
            Op::StorageLive(1),
            mk_replace(0, 1, 102),
            Op::StorageDead(1),
        ],
        vec![mk_replace(0, 0, 102)],
        vec![Op::Move(0), Op::Init(0)],
    ];
    let exit_ops: Vec<Vec<Op>> = vec![vec![], vec![Op::Move(0)], vec![Op::ReplaceFresh(0)]];

    let mut checked_cfgs = 0usize;
    let mut checked_traces = 0usize;
    let mut checked_overwrites = 0usize;
    let mut checked_storage_ends = 0usize;

    // Loop shape: 0 (header) -> Branch(1 body, 2 exit); 1 -> Goto(0 back-edge); 2 -> Return
    for h_op in &header_ops {
        for b_op in &body_ops {
            for e_op in &exit_ops {
                let input = Input {
                    source_len: 1000,
                    types: vec![TypeClass::LexicalResource],
                    locals: vec![
                        Local {
                            ty: 0,
                            mutable: true,
                            scoped: false,
                            root: Root::Owned,
                        },
                        Local {
                            ty: 0,
                            mutable: true,
                            scoped: true,
                            root: Root::Owned,
                        },
                    ],
                    callees: vec![],
                    entry: 0,
                    blocks: vec![
                        mk_block(h_op.clone(), Edge::Branch(1, 2), 10),
                        mk_block(b_op.clone(), Edge::Goto(0), 100),
                        mk_block(e_op.clone(), Edge::Return, 200),
                    ],
                };

                let Ok(flag_plan) = cleanup::flow_flags(&input) else {
                    continue;
                };
                let replay = trace::Replay::new(&input).expect("accepted cyclic CFG replays");
                checked_cfgs += 1;

                for path in [vec![0, 2], vec![0, 1, 0, 2], vec![0, 1, 0, 1, 0, 2]] {
                    let events = replay.replay(&path).expect("valid loop unroll path");
                    let expected_overwrites: Vec<DropSite> = events
                        .iter()
                        .filter(|ev| ev.disposition == trace::Disposition::Overwrite)
                        .map(|ev| (ev.step, ev.statement, ev.owner))
                        .collect();
                    let expected_storage_ends: Vec<DropSite> = events
                        .iter()
                        .filter(|ev| ev.disposition == trace::Disposition::StorageDead)
                        .map(|ev| (ev.step, ev.statement, ev.owner))
                        .collect();
                    let expected_returns: Vec<usize> = events
                        .iter()
                        .filter(|ev| ev.disposition == trace::Disposition::Return)
                        .map(|ev| ev.owner)
                        .collect();

                    let (actual_overwrites, actual_storage_ends, actual_returns) =
                        simulate_flow_flag_plan_full(&input, &flag_plan, &path);
                    assert_eq!(
                        actual_overwrites, expected_overwrites,
                        "T6 cyclic overwrite mismatch on path {path:?}"
                    );
                    assert_eq!(
                        actual_storage_ends, expected_storage_ends,
                        "T6 cyclic storage_end mismatch on path {path:?}"
                    );
                    assert_eq!(
                        actual_returns, expected_returns,
                        "T6 cyclic return mismatch on path {path:?}"
                    );
                    checked_overwrites += expected_overwrites.len();
                    checked_storage_ends += expected_storage_ends.len();
                    checked_traces += 1;
                }
            }
        }
    }

    assert!(
        checked_cfgs >= 12
            && checked_traces >= 36
            && checked_overwrites >= 12
            && checked_storage_ends >= 6,
        "expected rich cyclic flow_flags coverage, got {checked_cfgs} CFGs / {checked_traces} traces / {checked_overwrites} overwrites / {checked_storage_ends} storage_ends"
    );
}

/// 按拓扑序编号，枚举每块的空、单、双后继集合。双后继取升序，重边等价于单后继。
fn for_each_dag(id: usize, edges: &mut [Edge], check: &mut impl FnMut(&[Edge])) {
    let n = edges.len();
    if id == n {
        check(edges);
        return;
    }
    let mut visit = |edge| {
        edges[id] = edge;
        for_each_dag(id + 1, edges, check);
    };
    visit(Edge::Return);
    for left in id + 1..n {
        visit(Edge::Goto(left));
        for right in left + 1..n {
            visit(Edge::Branch(left, right));
        }
    }
}

/// T6 穷举图形，操作固定。跳过块 3 可保留槽 0 的旧实例，走过它则转给槽 1，
/// 使后续覆盖析构既有必执行，也有依赖路径的情形。
#[test]
fn t6_all_forward_dags_up_to_six_blocks_match_independent_paths() {
    use lang_frontend_kernel::cleanup::{Action, ResourceId};
    use lang_frontend_kernel::input::Argument;

    let ops = [
        Op::Init(0),
        Op::Init(1),
        Op::Init(2),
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
        Op::ReplaceFresh(2),
        Op::ReplaceFresh(0),
    ];
    let (mut dags, mut paths, mut overwrites) = (0, 0, 0);
    for n in 1..=ops.len() {
        for_each_dag(0, &mut vec![Edge::Return; n], &mut |edges| {
            let blocks = edges
                .iter()
                .zip(&ops)
                .map(|(&edge, op)| mk_block(vec![op.clone()], edge, SITE.start))
                .collect();
            let input = mk_input(3, blocks);
            let checked = analyze(validate(input.clone()).unwrap()).unwrap();
            let mut plan = cleanup::plan(&checked).unwrap();
            let flags = cleanup::return_flags(&checked).unwrap();
            dags += 1;

            // 任何路径都是从块 0 开始的严格递增子序列。独立核对全部边和返回点，
            // 避免计划与路径枚举共用 successors 或 replay_events 时相互掩盖遗漏。
            for mask in (1..1 << n).step_by(2) {
                let path: Vec<_> = (0..n).filter(|id| mask & (1 << id) != 0).collect();
                if !matches!(edges[*path.last().unwrap()], Edge::Return)
                    || !path.windows(2).all(|pair| match edges[pair[0]] {
                        Edge::Return => false,
                        Edge::Goto(a) => pair[1] == a,
                        Edge::Branch(a, b) => pair[1] == a || pair[1] == b,
                    })
                {
                    continue;
                }
                let mut slots = [None; 3];
                let mut drops = Vec::new();
                for (step, &block) in path.iter().enumerate() {
                    let (owner, fresh) = match ops[block] {
                        Op::Init(owner) | Op::ReplaceFresh(owner) => (
                            owner,
                            ResourceId {
                                block,
                                init_index: 0,
                            },
                        ),
                        Op::ReplaceFrom { source, to } => (to, slots[source.local].take().unwrap()),
                        _ => unreachable!(),
                    };
                    if let Some(old) = slots[owner].replace(fresh) {
                        drops.push((step, 0, owner));
                        assert!(flags.overwrites[&(block, 0)].origins.contains(&old));
                    }
                }
                let actions: Vec<_> = slots
                    .into_iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(owner, slot)| slot.map(|resource| Action { owner, resource }))
                    .collect();
                let exit = *path.last().unwrap();
                for action in &actions {
                    assert!(
                        flags.returns[&exit].iter().any(|entry| {
                            entry.owner == action.owner && entry.origins.contains(&action.resource)
                        }),
                        "{edges:?} {path:?} {action:?}"
                    );
                }
                let owners = actions.iter().map(|a| a.owner).collect();
                assert_eq!(plan.remove(&path), Some(actions), "{edges:?} {path:?}");
                paths += 1;
                overwrites += drops.len();
                assert_eq!(
                    simulate_flag_plan_full(&input, &flags, &path),
                    (drops, owners),
                    "{edges:?} {path:?}"
                );
            }
            assert!(plan.is_empty(), "计划含额外路径 {edges:?} {plan:?}");
        });
    }
    assert_eq!((dags, paths, overwrites), (10_539, 22_223, 14_102));
}
