//! C03（v2-kernel-roadmap）：`cleanup` 真实引擎（`dag_flags` / `flow_flags` / `return_flags` /
//! `plan` / `verify` / `uniform_returns` / `conditional_returns`）的全组合路径模拟与故障注入测试。
//!
//! 覆盖：
//! 1. 菱形分支全组合（81 组 2-local × 2-arm Keep/Move/ReplaceFresh）——验证 `dag_flags == flow_flags`，
//!    路径模拟零双析构、零泄漏、严格逆声明序，且返回析构序列与 `cleanup::plan` 逐项一致；
//! 2. 提前返回 + 穿透双出口全组合（81 组）——验证多 Return 块上的标志清理与 `plan`/`verify` 一致；
//! 3. 循环回边（0/1/2/3 次迭代）——覆盖循环外初始化+体内替换、循环外未初始化+体内首次写入/再次覆盖、
//!    循环体内条件移出+恢复、以及循环体内显式 `StorageLive`/`StorageDead`；
//! 4. `LexicalResource` 与 `PureMoveOnly` 混合分区、`ReplaceFrom` 异槽/同槽覆盖；
//! 5. 故障注入——验证 `cleanup::verify` 拒绝缺路径、多路径、错序、重复、错资源身份与跨路径互换。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, FlowFlagPlan, OwnerResources, Plan, ResourceId, conditional_returns, dag_flags,
    flow_flags, plan, return_flags, uniform_returns, verify,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BlockId, Edge, Input, Local, LocalId, Mode, Op, Parameter, Root, Span,
    Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const SITE: Span = Span { start: 1, end: 2 };

fn mk_block(ops: Vec<Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

fn mk_input(
    types: Vec<TypeClass>,
    locals: Vec<Local>,
    callees: Vec<Vec<Parameter>>,
    blocks: Vec<Block>,
) -> Input {
    Input {
        source_len: 2,
        types,
        locals,
        callees,
        entry: 0,
        blocks,
    }
}

fn owned_local(ty: usize, scoped: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable: true,
    }
}

#[derive(Debug, Default)]
struct SimReport {
    overwrite_drops: Vec<(BlockId, usize, LocalId, ResourceId)>,
    storage_end_drops: Vec<(BlockId, usize, LocalId, ResourceId)>,
    return_lexical_drops: Vec<Action>,
    return_immediate_drops: Vec<Action>,
}

/// 按真实运行时语义沿指定执行轨迹（支持 DAG 与带回边的多轮循环轨迹）模拟 `FlowFlagPlan`：
/// - 每次覆盖/离域/返回释放前校验槽确实存活（零双析构）且资源来源属于 `slot.origins`；
/// - 每条语句后校验 `plan.flags` 中每个槽的运行时标志与真实存活状态严格同步；
/// - 返回清理后校验 `live.is_empty()`（零泄漏）且词法出口满足严格逆声明序。
fn simulate_flag_plan(input: &Input, fp: &FlowFlagPlan, trace: &[BlockId]) -> SimReport {
    assert!(!trace.is_empty(), "trace must not be empty");
    assert_eq!(trace[0], input.entry, "trace must start at entry");
    for w in trace.windows(2) {
        assert!(
            input.blocks[w[0]].edge.successors().any(|s| s == w[1]),
            "trace step {:?} -> {:?} is not a valid CFG edge",
            w[0],
            w[1]
        );
    }
    let last_block = *trace.last().unwrap();
    assert!(
        matches!(input.blocks[last_block].edge, Edge::Return),
        "trace must end at Edge::Return"
    );

    let mut live: BTreeMap<LocalId, ResourceId> = BTreeMap::new();
    let mut flags: BTreeMap<LocalId, bool> = fp.flags.iter().map(|&l| (l, false)).collect();
    let mut report = SimReport::default();

    let should_drop = |slot: &OwnerResources, flags: &BTreeMap<LocalId, bool>| -> bool {
        if slot.always_owned {
            true
        } else {
            *flags
                .get(&slot.owner)
                .expect("conditional cleanup slot must be tracked in plan.flags")
        }
    };

    for &bid in trace {
        let block = &input.blocks[bid];
        let block_writes = fp.writes.get(&bid).map(Vec::as_slice).unwrap_or(&[]);

        for (stmt_idx, stmt) in block.statements.iter().enumerate() {
            // 1. 语句前覆盖清理（词法 + 立即释放）
            if let Some(slot) = fp.overwrites.get(&(bid, stmt_idx))
                && should_drop(slot, &flags)
            {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!(
                        "double-drop or empty overwrite drop at ({bid}, {stmt_idx}) for local {}",
                        slot.owner
                    )
                });
                assert!(
                    slot.origins.contains(&res),
                    "overwrite resource {res:?} not in {:?}",
                    slot.origins
                );
                report
                    .overwrite_drops
                    .push((bid, stmt_idx, slot.owner, res));
            }
            if let Some(slot) = fp.immediate.overwrites.get(&(bid, stmt_idx))
                && should_drop(slot, &flags)
            {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!("double-drop or empty immediate overwrite at ({bid}, {stmt_idx}) for local {}", slot.owner)
                });
                assert!(slot.origins.contains(&res));
                report
                    .overwrite_drops
                    .push((bid, stmt_idx, slot.owner, res));
            }

            // 2. 语句前离域清理（词法 + 立即释放）
            if let Some(slot) = fp.storage_ends.get(&(bid, stmt_idx))
                && should_drop(slot, &flags)
            {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!(
                        "double-drop or empty storage_end at ({bid}, {stmt_idx}) for local {}",
                        slot.owner
                    )
                });
                assert!(slot.origins.contains(&res));
                report
                    .storage_end_drops
                    .push((bid, stmt_idx, slot.owner, res));
            }
            if let Some(slot) = fp.immediate.storage_ends.get(&(bid, stmt_idx))
                && should_drop(slot, &flags)
            {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!("double-drop or empty immediate storage_end at ({bid}, {stmt_idx}) for local {}", slot.owner)
                });
                assert!(slot.origins.contains(&res));
                report
                    .storage_end_drops
                    .push((bid, stmt_idx, slot.owner, res));
            }

            // 3. 语句本体对真实资源所有权表的状态转移
            match &stmt.op {
                Op::StorageLive(_) => {}
                Op::StorageDead(local) => {
                    assert!(
                        !live.contains_key(local),
                        "leak at StorageDead({local}) in ({bid}, {stmt_idx})"
                    );
                }
                Op::Init(local) | Op::ReplaceFresh(local) => {
                    assert!(
                        !live.contains_key(local),
                        "leak before Init/ReplaceFresh({local}) in ({bid}, {stmt_idx})"
                    );
                    live.insert(
                        *local,
                        ResourceId {
                            block: bid,
                            init_index: stmt_idx,
                        },
                    );
                }
                Op::Move(local) | Op::MoveCapture(local) => {
                    assert!(
                        live.remove(local).is_some(),
                        "move from empty local {local} at ({bid}, {stmt_idx})"
                    );
                }
                Op::ReplaceFrom { source, to } => {
                    if source.local != *to {
                        let rhs = live.remove(&source.local).unwrap_or_else(|| {
                            panic!(
                                "ReplaceFrom empty source {} at ({bid}, {stmt_idx})",
                                source.local
                            )
                        });
                        assert!(
                            !live.contains_key(to),
                            "leak before ReplaceFrom into {to} at ({bid}, {stmt_idx})"
                        );
                        live.insert(*to, rhs);
                    } else {
                        assert!(
                            live.contains_key(to),
                            "self-ReplaceFrom on empty local {to} at ({bid}, {stmt_idx})"
                        );
                    }
                }
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                    let res = live.remove(from).unwrap_or_else(|| {
                        panic!("transfer from empty local {from} at ({bid}, {stmt_idx})")
                    });
                    assert!(
                        !live.contains_key(to),
                        "transfer overwrote live local {to} at ({bid}, {stmt_idx})"
                    );
                    live.insert(*to, res);
                }
                Op::CallUnit {
                    callee, arguments, ..
                } => {
                    for (param, arg) in input.callees[*callee].iter().zip(arguments) {
                        if param.mode == Mode::Own {
                            assert!(
                                live.remove(&arg.local).is_some(),
                                "own arg {} empty at ({bid}, {stmt_idx})",
                                arg.local
                            );
                        }
                    }
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => {
                    for (param, arg) in input.callees[*callee].iter().zip(arguments) {
                        if param.mode == Mode::Own {
                            assert!(
                                live.remove(&arg.local).is_some(),
                                "own arg {} empty at ({bid}, {stmt_idx})",
                                arg.local
                            );
                        }
                    }
                }
                Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_)
                | Op::Write(_)
                | Op::MoveComponent { .. }
                | Op::Escape(_)
                | Op::ThreadCapture { .. } => {}
            }

            // 4. 应用本语句的标志写回
            for fw in block_writes.iter().filter(|w| w.statement == stmt_idx) {
                let entry = flags
                    .get_mut(&fw.owner)
                    .expect("FlagWrite owner must be in plan.flags");
                *entry = fw.owned;
            }

            // 5. 不变量：每个受追踪槽的标志位必须严格等于其真实存活状态
            for (&owner, &flag_val) in &flags {
                assert_eq!(
                    flag_val,
                    live.contains_key(&owner),
                    "flag desync for local {owner} after ({bid}, {stmt_idx})"
                );
            }
        }
    }

    // 6. Return 块出口清理：词法槽按严格逆声明序，纯移动槽立即释放
    if let Some(slots) = fp.returns.get(&last_block) {
        let mut prev_owner: Option<LocalId> = None;
        for slot in slots {
            if let Some(prev) = prev_owner {
                assert!(
                    prev > slot.owner,
                    "return lexical drops must be strictly reverse declaration order: {prev} vs {}",
                    slot.owner
                );
            }
            prev_owner = Some(slot.owner);
            if should_drop(slot, &flags) {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!(
                        "double-drop or empty return drop at block {last_block} for local {}",
                        slot.owner
                    )
                });
                assert!(slot.origins.contains(&res));
                report.return_lexical_drops.push(Action {
                    owner: slot.owner,
                    resource: res,
                });
            }
        }
    }
    if let Some(slots) = fp.immediate.returns.get(&last_block) {
        for slot in slots {
            if should_drop(slot, &flags) {
                let res = live.remove(&slot.owner).unwrap_or_else(|| {
                    panic!(
                        "double-drop or empty immediate return drop at block {last_block} for local {}",
                        slot.owner
                    )
                });
                assert!(slot.origins.contains(&res));
                report.return_immediate_drops.push(Action {
                    owner: slot.owner,
                    resource: res,
                });
            }
        }
    }

    // 7. 零泄漏终态检查
    assert!(
        live.is_empty(),
        "resource leak at return block {last_block}: remaining {live:?}"
    );
    report
}

#[derive(Clone, Copy)]
enum ArmOp {
    Keep,
    Move,
    ReplaceFresh,
}

const ARM_OPS: [ArmOp; 3] = [ArmOp::Keep, ArmOp::Move, ArmOp::ReplaceFresh];

fn emit_arm_op(ops: &mut Vec<Op>, local: LocalId, op: ArmOp) {
    match op {
        ArmOp::Keep => {}
        ArmOp::Move => ops.push(Op::Move(local)),
        ArmOp::ReplaceFresh => ops.push(Op::ReplaceFresh(local)),
    }
}

#[test]
fn c03_exhaustive_diamond_branch_combinations_sound_and_order_preserving() {
    let mut tested = 0usize;
    for a0 in ARM_OPS {
        for a1 in ARM_OPS {
            for b0 in ARM_OPS {
                for b1 in ARM_OPS {
                    let mut left_ops = Vec::new();
                    emit_arm_op(&mut left_ops, 0, a0);
                    emit_arm_op(&mut left_ops, 1, a1);

                    let mut right_ops = Vec::new();
                    emit_arm_op(&mut right_ops, 0, b0);
                    emit_arm_op(&mut right_ops, 1, b1);

                    let input = mk_input(
                        vec![TypeClass::LexicalResource],
                        vec![owned_local(0, false), owned_local(0, false)],
                        vec![],
                        vec![
                            mk_block(vec![Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
                            mk_block(left_ops, Edge::Goto(3)),
                            mk_block(right_ops, Edge::Goto(3)),
                            mk_block(vec![], Edge::Return),
                        ],
                    );

                    let fp_dag = dag_flags(&input).expect("dag_flags should succeed");
                    let fp_flow = flow_flags(&input).expect("flow_flags should succeed");
                    assert_eq!(
                        fp_dag, fp_flow,
                        "dag_flags and flow_flags must agree on acyclic diamond"
                    );

                    let checked = analyze(validate(input.clone()).unwrap()).unwrap();
                    let exact_plan = plan(&checked).expect("plan should succeed");
                    assert_eq!(verify(&checked, &exact_plan), Ok(()));
                    let rf = return_flags(&checked).expect("return_flags should succeed");
                    assert_eq!(rf.returns, fp_dag.returns);
                    assert_eq!(rf.overwrites, fp_dag.overwrites);
                    assert_eq!(rf.flags, fp_dag.flags);
                    assert_eq!(rf.writes, fp_dag.writes);

                    for path in [vec![0, 1, 3], vec![0, 2, 3]] {
                        let sim = simulate_flag_plan(&input, &fp_dag, &path);
                        assert_eq!(
                            sim.return_lexical_drops, exact_plan[&path],
                            "flag simulation return drops must match exact plan on path {path:?}"
                        );
                    }
                    tested += 1;
                }
            }
        }
    }
    assert_eq!(tested, 81);
}

#[test]
fn c03_exhaustive_early_return_and_fallthrough_dual_exits() {
    let mut tested = 0usize;
    for e0 in ARM_OPS {
        for e1 in ARM_OPS {
            for f0 in ARM_OPS {
                for f1 in ARM_OPS {
                    let mut early_ops = Vec::new();
                    emit_arm_op(&mut early_ops, 0, e0);
                    emit_arm_op(&mut early_ops, 1, e1);

                    let mut fall_ops = Vec::new();
                    emit_arm_op(&mut fall_ops, 0, f0);
                    emit_arm_op(&mut fall_ops, 1, f1);

                    // 0 -> Branch(1 [early Return], 2 -> Branch(3 [fall_ops], 4 [keep]) -> 5 [Return])
                    let input = mk_input(
                        vec![TypeClass::LexicalResource],
                        vec![owned_local(0, false), owned_local(0, false)],
                        vec![],
                        vec![
                            mk_block(vec![Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
                            mk_block(early_ops, Edge::Return),
                            mk_block(vec![], Edge::Branch(3, 4)),
                            mk_block(fall_ops, Edge::Goto(5)),
                            mk_block(vec![], Edge::Goto(5)),
                            mk_block(vec![], Edge::Return),
                        ],
                    );

                    let fp_dag = dag_flags(&input).expect("dag_flags should succeed");
                    let fp_flow = flow_flags(&input).expect("flow_flags should succeed");
                    assert_eq!(fp_dag, fp_flow);

                    let checked = analyze(validate(input.clone()).unwrap()).unwrap();
                    let exact_plan = plan(&checked).expect("plan should succeed");
                    assert_eq!(verify(&checked, &exact_plan), Ok(()));

                    // 若 uniform_returns 成功，则 conditional_returns 必成功且无 IfOwned。
                    if let Ok(unif) = uniform_returns(&checked) {
                        let cond = conditional_returns(&checked).unwrap();
                        assert_eq!(unif.len(), cond.len());
                    }

                    for path in [vec![0, 1], vec![0, 2, 3, 5], vec![0, 2, 4, 5]] {
                        let sim = simulate_flag_plan(&input, &fp_dag, &path);
                        assert_eq!(sim.return_lexical_drops, exact_plan[&path]);
                    }
                    tested += 1;
                }
            }
        }
    }
    assert_eq!(tested, 81);
}

#[test]
fn c03_loop_backedge_flow_flags_sound_across_zero_to_three_iterations() {
    // 模式 A：循环外初始化 + 循环体内条件移出并重新初始化 + 回边。
    // 0(Init(0)) -> 1(header: Branch(2, 5))
    // 2(Branch(3, 4))
    // 3(Move(0), Init(0)) -> 1
    // 4() -> 1
    // 5(Return)
    let input_a = mk_input(
        vec![TypeClass::LexicalResource],
        vec![owned_local(0, false)],
        vec![],
        vec![
            mk_block(vec![Op::Init(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Branch(2, 5)),
            mk_block(vec![], Edge::Branch(3, 4)),
            mk_block(vec![Op::Move(0), Op::Init(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Goto(1)),
            mk_block(vec![], Edge::Return),
        ],
    );
    let fp_a = flow_flags(&input_a).expect("flow_flags A");
    for trace in [
        vec![0, 1, 5],
        vec![0, 1, 2, 3, 1, 5],
        vec![0, 1, 2, 4, 1, 2, 3, 1, 5],
        vec![0, 1, 2, 3, 1, 2, 3, 1, 2, 4, 1, 5],
    ] {
        let sim = simulate_flag_plan(&input_a, &fp_a, &trace);
        assert_eq!(sim.return_lexical_drops.len(), 1);
    }

    // 模式 B：循环外初始化 + 循环体内 ReplaceFresh（每轮覆盖析构上一轮实例）+ 回边。
    let input_b = mk_input(
        vec![TypeClass::LexicalResource],
        vec![owned_local(0, false)],
        vec![],
        vec![
            mk_block(vec![Op::Init(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Branch(2, 3)),
            mk_block(vec![Op::ReplaceFresh(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Return),
        ],
    );
    let fp_b = flow_flags(&input_b).expect("flow_flags B");
    for iters in 0..=3usize {
        let mut trace = vec![0, 1];
        for _ in 0..iters {
            trace.push(2);
            trace.push(1);
        }
        trace.push(3);
        let sim = simulate_flag_plan(&input_b, &fp_b, &trace);
        assert_eq!(sim.overwrite_drops.len(), iters);
        assert_eq!(sim.return_lexical_drops.len(), 1);
    }

    // 模式 C：循环外未初始化 + 循环体内 ReplaceFresh（首轮不析构、后续轮次按标志析构旧值；
    // 0 轮退出不析构，>=1 轮退出按标志析构末轮实例）。
    let input_c = mk_input(
        vec![TypeClass::LexicalResource],
        vec![owned_local(0, false)],
        vec![],
        vec![
            mk_block(vec![], Edge::Goto(1)),
            mk_block(vec![], Edge::Branch(2, 3)),
            mk_block(vec![Op::ReplaceFresh(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Return),
        ],
    );
    let fp_c = flow_flags(&input_c).expect("flow_flags C");
    assert!(
        fp_c.flags.contains(&0),
        "uninitialized-before-loop slot must require a runtime flag"
    );
    for iters in 0..=3usize {
        let mut trace = vec![0, 1];
        for _ in 0..iters {
            trace.push(2);
            trace.push(1);
        }
        trace.push(3);
        let sim = simulate_flag_plan(&input_c, &fp_c, &trace);
        assert_eq!(sim.overwrite_drops.len(), iters.saturating_sub(1));
        assert_eq!(sim.return_lexical_drops.len(), usize::from(iters > 0));
    }

    // 模式 D：循环体内显式作用域 StorageLive + Init + 条件 Move + StorageDead + 回边。
    let input_d = mk_input(
        vec![TypeClass::LexicalResource],
        vec![owned_local(0, true)],
        vec![],
        vec![
            mk_block(vec![], Edge::Goto(1)),
            mk_block(vec![], Edge::Branch(2, 6)),
            mk_block(vec![Op::StorageLive(0), Op::Init(0)], Edge::Branch(3, 4)),
            mk_block(vec![Op::Move(0)], Edge::Goto(5)),
            mk_block(vec![], Edge::Goto(5)),
            mk_block(vec![Op::StorageDead(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Return),
        ],
    );
    let fp_d = flow_flags(&input_d).expect("flow_flags D");
    assert!(fp_d.flags.contains(&0));
    let trace_d = vec![0, 1, 2, 3, 5, 1, 2, 4, 5, 1, 2, 3, 5, 1, 6];
    let sim_d = simulate_flag_plan(&input_d, &fp_d, &trace_d);
    assert_eq!(sim_d.storage_end_drops.len(), 1);
    assert!(sim_d.return_lexical_drops.is_empty());
}

#[test]
fn c03_mixed_lexical_and_pure_move_only_partition_and_replace_from() {
    // local 0: LexicalResource (unscoped)
    // local 1: PureMoveOnly (unscoped)
    // local 2: LexicalResource (scoped)
    // local 3: PureMoveOnly (scoped)
    let input = mk_input(
        vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        vec![
            owned_local(0, false),
            owned_local(1, false),
            owned_local(0, true),
            owned_local(1, true),
        ],
        vec![],
        vec![
            mk_block(
                vec![
                    Op::Init(0),
                    Op::Init(1),
                    Op::StorageLive(2),
                    Op::Init(2),
                    Op::StorageLive(3),
                    Op::Init(3),
                ],
                Edge::Branch(1, 2),
            ),
            // 左支：异槽 ReplaceFrom（2->0, 3->1），并对 0 做同槽自赋值（不应触发额外析构）
            mk_block(
                vec![
                    Op::ReplaceFrom {
                        source: Argument {
                            local: 2,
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
                        to: 0,
                    },
                    Op::ReplaceFrom {
                        source: Argument {
                            local: 3,
                            span: SITE,
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        },
                        to: 1,
                    },
                ],
                Edge::Goto(3),
            ),
            // 右支：保持 2、3 存活直到合流块 StorageDead
            mk_block(vec![], Edge::Goto(3)),
            mk_block(vec![Op::StorageDead(3), Op::StorageDead(2)], Edge::Return),
        ],
    );

    let fp = dag_flags(&input).expect("mixed dag_flags should succeed");
    assert_eq!(fp, flow_flags(&input).unwrap());

    // 验证词法动作与立即释放严格不相交：
    let lex_owners: BTreeSet<LocalId> = fp
        .returns
        .values()
        .flatten()
        .chain(fp.overwrites.values())
        .chain(fp.storage_ends.values())
        .map(|s| s.owner)
        .collect();
    let imm_owners: BTreeSet<LocalId> = fp
        .immediate
        .returns
        .values()
        .flatten()
        .chain(fp.immediate.overwrites.values())
        .chain(fp.immediate.storage_ends.values())
        .map(|s| s.owner)
        .collect();
    assert!(lex_owners.is_disjoint(&imm_owners));
    assert_eq!(lex_owners, BTreeSet::from([0, 2]));
    assert_eq!(imm_owners, BTreeSet::from([1, 3]));

    // 模拟左右两条路径
    let sim_left = simulate_flag_plan(&input, &fp, &[0, 1, 3]);
    assert_eq!(sim_left.overwrite_drops.len(), 2);
    assert!(sim_left.storage_end_drops.is_empty());
    assert_eq!(sim_left.return_lexical_drops.len(), 1);
    assert_eq!(sim_left.return_immediate_drops.len(), 1);

    let sim_right = simulate_flag_plan(&input, &fp, &[0, 2, 3]);
    assert!(sim_right.overwrite_drops.is_empty());
    assert_eq!(sim_right.storage_end_drops.len(), 2);
    assert_eq!(sim_right.return_lexical_drops.len(), 1);
    assert_eq!(sim_right.return_immediate_drops.len(), 1);
}

#[test]
fn c03_verify_rejects_fault_injected_plans_on_branch_and_early_return() {
    let call_own = |local| Op::CallUnit {
        callee: 0,
        reserved_receiver: false,
        arguments: vec![Argument {
            local,
            span: SITE,
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
    };
    let input = mk_input(
        vec![TypeClass::LexicalResource],
        vec![owned_local(0, false), owned_local(0, false)],
        vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        vec![
            mk_block(vec![Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
            mk_block(vec![call_own(0)], Edge::Return),
            mk_block(vec![Op::ReplaceFresh(1)], Edge::Return),
        ],
    );
    let checked = analyze(validate(input).unwrap()).unwrap();
    let valid = plan(&checked).unwrap();
    assert_eq!(verify(&checked, &valid), Ok(()));

    let p_early = vec![0, 1];
    let p_fall = vec![0, 2];

    // 1. 缺路径
    let mut missing = valid.clone();
    missing.remove(&p_early);
    assert!(matches!(
        verify(&checked, &missing),
        Err(Failure::Invalid(_))
    ));

    // 2. 多出未知路径
    let mut extra = valid.clone();
    extra.insert(vec![0], vec![]);
    assert!(matches!(verify(&checked, &extra), Err(Failure::Invalid(_))));

    // 3. 跨出口互换动作
    let mut swapped = Plan::new();
    swapped.insert(p_early.clone(), valid[&p_fall].clone());
    swapped.insert(p_fall.clone(), valid[&p_early].clone());
    assert!(matches!(
        verify(&checked, &swapped),
        Err(Failure::Invalid(_))
    ));

    // 4. 出口析构顺序反转（违背逆声明序）
    let mut wrong_order = valid.clone();
    wrong_order.get_mut(&p_fall).unwrap().reverse();
    assert!(matches!(
        verify(&checked, &wrong_order),
        Err(Failure::Invalid(_))
    ));

    // 5. 重复析构同一槽
    let mut dup = valid.clone();
    let first = dup[&p_fall][0];
    dup.get_mut(&p_fall).unwrap().push(first);
    assert!(matches!(verify(&checked, &dup), Err(Failure::Invalid(_))));

    // 6. 错资源身份（将 ReplaceFresh 新实例篡改为 Init 旧实例）
    let mut wrong_res = valid;
    wrong_res.get_mut(&p_fall).unwrap()[0].resource = ResourceId {
        block: 0,
        init_index: 1,
    };
    assert!(matches!(
        verify(&checked, &wrong_res),
        Err(Failure::Invalid(_))
    ));
}
