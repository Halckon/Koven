//! 离线所有权内核 T2 / T5 / T6 Rust 有界穷举对照测试。
//! 对应 docs/proposals/offline-kernel-formal-verification.md (F-1 / F-3 / F-4)。

use koven_offline_kernel::cleanup::{self, FlagWrite, ReturnFlagPlan};
use koven_offline_kernel::graph::validate;
use koven_offline_kernel::input::{Block, Edge, Input, Local, Op, Span, Statement, TypeClass};
use koven_offline_kernel::ownership::{analyze, check_flow};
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
            };
            local_count
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

/// 沿一条具体返回路径模拟 `ReturnFlagPlan` 的标志写入与出口析构动作。
fn simulate_flag_plan_return_owners(plan: &ReturnFlagPlan, path: &[usize]) -> Vec<usize> {
    let mut flags: BTreeMap<usize, bool> = plan.flags.iter().map(|&id| (id, false)).collect();
    for &block_id in path {
        if let Some(writes) = plan.writes.get(&block_id) {
            for &FlagWrite { owner, owned, .. } in writes {
                flags.insert(owner, owned);
            }
        }
    }
    let exit_block = *path.last().expect("non-empty return path");
    let Some(entries) = plan.returns.get(&exit_block) else {
        return Vec::new();
    };
    let mut dropped = Vec::new();
    for entry in entries {
        if entry.always_owned || *flags.get(&entry.owner).unwrap_or(&false) {
            dropped.push(entry.owner);
        }
    }
    dropped
}

/// T6 + T5 有界穷举：在所有 4 块菱形 DAG（2 槽）上，
/// 核对 `return_flags` 模拟结果与 `cleanup::plan` 全路径枚举逐路径完全一致，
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
                    let Ok(valid) = validate(input) else { continue };
                    let Ok(checked) = analyze(valid) else {
                        continue;
                    };

                    let full_plan = cleanup::plan(&checked).expect("small DAG within budget");
                    let flag_plan = cleanup::return_flags(&checked).expect("flag plan succeeds");
                    let res_summary =
                        cleanup::return_resources(&checked).expect("return_resources succeeds");
                    checked_dags += 1;

                    // T6: exact owner drop sequence match on every concrete path
                    for (path, actions) in &full_plan {
                        let expected_owners: Vec<usize> = actions.iter().map(|a| a.owner).collect();
                        let actual_owners = simulate_flag_plan_return_owners(&flag_plan, path);
                        assert_eq!(
                            actual_owners, expected_owners,
                            "T6 mismatch on path {path:?} for b0={b0:?}, b1={b1:?}, b2={b2:?}, b3={b3:?}"
                        );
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
        checked_dags >= 80 && checked_paths >= 160,
        "expected rich DAG coverage, got {checked_dags} DAGs / {checked_paths} paths"
    );
}

/// T6 扩展：5 块嵌套分支 + 3 槽（含局部移交与多出口）全路径对照。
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
                let Ok(valid) = validate(input) else { continue };
                let Ok(checked) = analyze(valid) else {
                    continue;
                };
                let full_plan = cleanup::plan(&checked).unwrap();
                let flag_plan = cleanup::return_flags(&checked).unwrap();
                checked_dags += 1;

                for (path, actions) in &full_plan {
                    let expected: Vec<usize> = actions.iter().map(|a| a.owner).collect();
                    let actual = simulate_flag_plan_return_owners(&flag_plan, path);
                    assert_eq!(actual, expected, "T6 5-block mismatch on path {path:?}");
                }
            }
        }
    }
    assert!(
        checked_dags >= 20,
        "expected >= 20 valid 5-block 3-slot DAGs, got {checked_dags}"
    );
}

/// T2 有界穷举：含回边循环的 3–4 块 CFG 上，`check_flow` 与 `flow_flags` 均必然终止且 verdict 一致。
#[test]
fn t2_cyclic_cfg_worklist_always_terminates_and_flow_flags_agrees() {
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
