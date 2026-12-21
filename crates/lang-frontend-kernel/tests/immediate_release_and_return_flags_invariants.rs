//! `PureMoveOnly` 立即释放（`FlowFlagPlan::immediate`）、`cleanup::return_flags` 投影一致性，
//! 以及 `FlagWrite` 集合/顺序结构不变量的独立参考解释器验证。
//!
//! 无外部依赖（内建 xorshift64 伪随机），与 `SPEC-1122..1125` 正交互补：
//! 1. 对 600 个混合 `LexicalResource` + `PureMoveOnly`（含 `scoped` 槽）的多块 DAG，
//!    用独立参考解释器沿每条可达路径追踪全部槽位生命周期，核验：
//!    - `plan.immediate.{overwrites, storage_ends, returns}` 触发的纯移动槽释放序列
//!      与参考解释器逐点一致；
//!    - `plan.{overwrites, storage_ends, returns}` 触发的词法槽析构序列
//!      与参考解释器逐点一致；
//!    - 纯移动槽与词法槽互不串表，且每条 `FlagWrite` 仅写入 `plan.flags` 内的槽、
//!      在块内按语句下标非递减排列；
//! 2. 对纯 `LexicalResource` 非 `scoped` DAG，校验 `cleanup::return_flags(&checked)`
//!    与 `cleanup::dag_flags(&input)` 的 `returns` / `overwrites` / `flags` / `writes` 完全相等；
//! 3. 对带环 `scoped` CFG（混合 `PureMoveOnly` + `LexicalResource`），校验 `0..=3` 与 `9` 轮下
//!    `immediate` 与词法清理的布尔标志机模拟均与参考解释器一致。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::cleanup::{self, FlowFlagPlan, OwnerResources};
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

    fn coin(&mut self, num: usize, den: usize) -> bool {
        self.gen_range(den) < num
    }
}

fn block(ops: Vec<Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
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

/// 枚举 DAG 上全部从入口到 Return 的完整路径。
fn enumerate_dag_paths(input: &Input) -> Vec<Vec<usize>> {
    let mut paths = Vec::new();
    let mut stack = vec![(input.entry, vec![input.entry])];
    while let Some((id, path)) = stack.pop() {
        let mut succs = input.blocks[id].edge.successors();
        let Some(first) = succs.next() else {
            paths.push(path);
            continue;
        };
        if let Some(second) = succs.next() {
            let mut alt = path.clone();
            alt.push(second);
            stack.push((second, alt));
        }
        let mut next = path;
        next.push(first);
        stack.push((first, next));
    }
    paths
}

#[derive(Default, Debug, PartialEq, Eq)]
struct PathDrops {
    lexical_drops: Vec<(usize, usize, bool, usize)>, // (step, stmt, is_storage_dead, owner)
    pure_drops: Vec<(usize, usize, bool, usize)>,
    lexical_returns: Vec<usize>,
    pure_returns: BTreeSet<usize>,
}

/// 独立参考解释器：逐语句模拟全部槽位的持有状态，不依赖 `cleanup` 内部实现。
fn reference_interpret_path(input: &Input, path: &[usize]) -> PathDrops {
    let mut held = vec![false; input.locals.len()];
    let mut out = PathDrops::default();
    let is_pure = |local: usize| input.types[input.locals[local].ty] == TypeClass::PureMoveOnly;

    for (step, &block_id) in path.iter().enumerate() {
        for (statement, stmt) in input.blocks[block_id].statements.iter().enumerate() {
            match &stmt.op {
                Op::StorageLive(_) => {}
                Op::StorageDead(local) => {
                    if held[*local] {
                        held[*local] = false;
                        let dst = if is_pure(*local) {
                            &mut out.pure_drops
                        } else {
                            &mut out.lexical_drops
                        };
                        dst.push((step, statement, true, *local));
                    }
                }
                Op::Init(local) => {
                    held[*local] = true;
                }
                Op::ReplaceFresh(local) => {
                    if held[*local] {
                        let dst = if is_pure(*local) {
                            &mut out.pure_drops
                        } else {
                            &mut out.lexical_drops
                        };
                        dst.push((step, statement, false, *local));
                    }
                    held[*local] = true;
                }
                Op::Move(local) => {
                    assert!(held[*local], "reference interpreter saw move of empty slot");
                    held[*local] = false;
                }
                Op::ReplaceFrom { source, to } => {
                    assert!(
                        held[source.local],
                        "reference interpreter saw empty RHS in ReplaceFrom"
                    );
                    if source.local != *to {
                        held[source.local] = false;
                        if held[*to] {
                            let dst = if is_pure(*to) {
                                &mut out.pure_drops
                            } else {
                                &mut out.lexical_drops
                            };
                            dst.push((step, statement, false, *to));
                        }
                        held[*to] = true;
                    }
                }
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                    assert!(
                        held[*from],
                        "reference interpreter saw empty source in Transfer"
                    );
                    held[*from] = false;
                    held[*to] = true;
                }
                Op::CallUnit {
                    callee, arguments, ..
                } => {
                    for (param, a) in input.callees[*callee].iter().zip(arguments) {
                        if param.mode == Mode::Own {
                            assert!(held[a.local]);
                            held[a.local] = false;
                        }
                    }
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => {
                    for (param, a) in input.callees[*callee].iter().zip(arguments) {
                        if param.mode == Mode::Own {
                            assert!(held[a.local]);
                            held[a.local] = false;
                        }
                    }
                }
                other => panic!("unexpected op in test generator: {other:?}"),
            }
        }
    }

    for (owner, &is_held) in held.iter().enumerate().rev() {
        if is_held {
            if is_pure(owner) {
                out.pure_returns.insert(owner);
            } else {
                out.lexical_returns.push(owner);
            }
        }
    }
    out
}

/// 验证 `FlowFlagPlan` 的表隔离与 `FlagWrite` 顺序/归属不变量。
fn assert_flag_plan_well_formed(input: &Input, plan: &FlowFlagPlan) {
    let is_pure = |local: usize| input.types[input.locals[local].ty] == TypeClass::PureMoveOnly;

    for slot in plan
        .returns
        .values()
        .flatten()
        .chain(plan.overwrites.values())
        .chain(plan.storage_ends.values())
    {
        assert!(
            !is_pure(slot.owner),
            "PureMoveOnly slot {} leaked into lexical table",
            slot.owner
        );
    }
    for slot in plan
        .immediate
        .returns
        .values()
        .flatten()
        .chain(plan.immediate.overwrites.values())
        .chain(plan.immediate.storage_ends.values())
    {
        assert!(
            is_pure(slot.owner),
            "LexicalResource slot {} leaked into immediate table",
            slot.owner
        );
    }
    for (&block_id, writes) in &plan.writes {
        let mut prev_stmt = 0usize;
        let stmt_len = input.blocks[block_id].statements.len();
        for w in writes {
            assert!(
                plan.flags.contains(&w.owner),
                "FlagWrite targets owner {} not in plan.flags",
                w.owner
            );
            assert!(
                w.statement < stmt_len,
                "FlagWrite statement {} out of bounds ({stmt_len})",
                w.statement
            );
            assert!(
                w.statement >= prev_stmt,
                "FlagWrite not sorted in block {block_id}: {prev_stmt} -> {}",
                w.statement
            );
            prev_stmt = w.statement;
        }
    }
}

/// 沿指定路径同时模拟词法槽与 `PureMoveOnly` 槽的运行时布尔标志机。
fn simulate_combined_flag_plan(input: &Input, plan: &FlowFlagPlan, path: &[usize]) -> PathDrops {
    let mut flags: BTreeMap<usize, bool> = plan.flags.iter().map(|&owner| (owner, false)).collect();
    let active = |slot: &OwnerResources, flags: &BTreeMap<usize, bool>| -> bool {
        slot.always_owned || flags[&slot.owner]
    };

    let mut out = PathDrops::default();
    for (step, &block_id) in path.iter().enumerate() {
        let writes = plan.writes.get(&block_id).map(Vec::as_slice).unwrap_or(&[]);
        let mut w_idx = 0usize;
        for statement in 0..input.blocks[block_id].statements.len() {
            if let Some(slot) = plan.overwrites.get(&(block_id, statement))
                && active(slot, &flags)
            {
                out.lexical_drops.push((step, statement, false, slot.owner));
            }
            if let Some(slot) = plan.immediate.overwrites.get(&(block_id, statement))
                && active(slot, &flags)
            {
                out.pure_drops.push((step, statement, false, slot.owner));
            }
            if let Some(slot) = plan.storage_ends.get(&(block_id, statement))
                && active(slot, &flags)
            {
                out.lexical_drops.push((step, statement, true, slot.owner));
            }
            if let Some(slot) = plan.immediate.storage_ends.get(&(block_id, statement))
                && active(slot, &flags)
            {
                out.pure_drops.push((step, statement, true, slot.owner));
            }
            while w_idx < writes.len() && writes[w_idx].statement == statement {
                let w = writes[w_idx];
                flags.insert(w.owner, w.owned);
                w_idx += 1;
            }
        }
        assert_eq!(w_idx, writes.len());
    }

    let last_block = *path.last().unwrap();
    if let Some(slots) = plan.returns.get(&last_block) {
        for slot in slots {
            if active(slot, &flags) {
                out.lexical_returns.push(slot.owner);
            }
        }
    }
    if let Some(slots) = plan.immediate.returns.get(&last_block) {
        for slot in slots {
            if active(slot, &flags) {
                out.pure_returns.insert(slot.owner);
            }
        }
    }
    out
}

fn gen_mixed_dag(rng: &mut Rng) -> Input {
    let types = vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly];
    let num_locals = 3;
    let locals: Vec<Local> = (0..num_locals)
        .map(|i| Local {
            ty: if i == 0 {
                0
            } else if i == 1 {
                1
            } else {
                rng.gen_range(2)
            },
            mutable: true,
            scoped: false,
            root: Root::Owned,
        })
        .collect();
    let callees = vec![
        vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }],
        vec![Parameter {
            ty: 1,
            mode: Mode::Own,
        }],
    ];
    let num_blocks = 3 + rng.gen_range(3); // 3..=5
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
                    let same: Vec<usize> = (0..num_locals)
                        .filter(|&k| locals[k].ty == l_ty && k != l)
                        .collect();
                    if let Some(&src) = same.first() {
                        Op::Transfer { from: src, to: l }
                    } else {
                        Op::Init(l)
                    }
                }
                4 => {
                    let same: Vec<usize> =
                        (0..num_locals).filter(|&k| locals[k].ty == l_ty).collect();
                    let src = same[rng.gen_range(same.len())];
                    Op::ReplaceFrom {
                        source: arg(src),
                        to: l,
                    }
                }
                _ => Op::CallUnit {
                    reserved_receiver: false,
                    callee: l_ty,
                    arguments: vec![arg(l)],
                },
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

#[test]
fn mixed_lexical_and_pure_move_dags_match_reference_interpreter() {
    let mut rng = Rng(0x1126_2026_CAFE_BABE);
    let mut accepted = 0usize;
    let mut paths_checked = 0usize;
    let mut saw_pure_overwrite = false;
    let mut saw_pure_return = false;

    for _ in 0..600 {
        let input = gen_mixed_dag(&mut rng);
        let Ok(plan) = cleanup::dag_flags(&input) else {
            continue;
        };
        accepted += 1;
        assert_flag_plan_well_formed(&input, &plan);

        for path in enumerate_dag_paths(&input) {
            let expected = reference_interpret_path(&input, &path);
            let actual = simulate_combined_flag_plan(&input, &plan, &path);
            assert_eq!(actual, expected, "mismatch on path {path:?}");
            saw_pure_overwrite |= !expected.pure_drops.is_empty();
            saw_pure_return |= !expected.pure_returns.is_empty();
            paths_checked += 1;
        }
    }

    assert!(
        accepted >= 30 && paths_checked >= 50 && saw_pure_overwrite && saw_pure_return,
        "insufficient coverage: accepted={accepted} paths={paths_checked} pure_ow={saw_pure_overwrite} pure_ret={saw_pure_return}"
    );
}

#[test]
fn return_flags_matches_dag_flags_projection_on_lexical_dags() {
    let cases = [
        // 1) 条件 Init + 覆写
        vec![
            block(vec![], Edge::Branch(1, 2)),
            block(vec![Op::Init(0)], Edge::Goto(3)),
            block(vec![Op::Init(1)], Edge::Goto(3)),
            block(vec![Op::ReplaceFresh(0)], Edge::Return),
        ],
        // 2) 自赋值与跨槽替换
        vec![block(
            vec![
                Op::Init(0),
                Op::Init(1),
                Op::ReplaceFrom {
                    source: arg(0),
                    to: 0,
                },
                Op::ReplaceFrom {
                    source: arg(1),
                    to: 0,
                },
            ],
            Edge::Return,
        )],
        // 3) 分支内条件转移后汇总
        vec![
            block(vec![Op::Init(0)], Edge::Branch(1, 2)),
            block(vec![Op::Transfer { from: 0, to: 1 }], Edge::Goto(3)),
            block(vec![], Edge::Goto(3)),
            block(vec![], Edge::Return),
        ],
    ];

    for blocks in cases {
        let input = Input {
            source_len: 2,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: false,
                    root: Root::Owned,
                };
                2
            ],
            callees: vec![],
            entry: 0,
            blocks,
        };
        let checked = ownership::analyze(graph::validate(input.clone()).unwrap()).unwrap();
        let ret = cleanup::return_flags(&checked).unwrap();
        let dag = cleanup::dag_flags(&input).unwrap();
        assert_flag_plan_well_formed(&input, &dag);
        assert_eq!(ret.returns, dag.returns);
        assert_eq!(ret.overwrites, dag.overwrites);
        assert_eq!(ret.flags, dag.flags);
        assert_eq!(ret.writes, dag.writes);
        assert!(dag.storage_ends.is_empty());
        assert!(dag.immediate.returns.is_empty());
        assert!(dag.immediate.overwrites.is_empty());
        assert!(dag.immediate.storage_ends.is_empty());
    }
}

#[test]
fn mixed_scoped_loops_immediate_and_lexical_flags_match_interpreter() {
    for (entry_init_pure, body_move_pure, body_replace_lex) in [
        (false, false, false),
        (true, false, true),
        (false, true, true),
        (true, true, false),
    ] {
        let mut entry_ops = vec![];
        if entry_init_pure {
            entry_ops.push(Op::Init(2));
        }
        let mut body_ops = vec![
            Op::StorageLive(0),
            Op::Init(0),
            Op::StorageLive(1),
            Op::Init(1),
        ];
        if body_replace_lex {
            body_ops.push(Op::ReplaceFresh(0));
        }
        if body_move_pure {
            body_ops.push(Op::Move(1));
        }
        body_ops.push(Op::StorageDead(1));
        body_ops.push(Op::StorageDead(0));

        let input = Input {
            source_len: 2,
            types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: true,
                    root: Root::Owned,
                },
                Local {
                    ty: 1,
                    mutable: true,
                    scoped: true,
                    root: Root::Owned,
                },
                Local {
                    ty: 1,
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

        let plan = cleanup::flow_flags(&input).expect("valid mixed scoped loop must succeed");
        assert_flag_plan_well_formed(&input, &plan);
        for iterations in [0usize, 1, 2, 3, 9] {
            let mut path = vec![0];
            path.extend(std::iter::repeat_n(1, iterations));
            path.push(2);
            let expected = reference_interpret_path(&input, &path);
            let actual = simulate_combined_flag_plan(&input, &plan, &path);
            assert_eq!(actual, expected, "mismatch for iterations={iterations}");
        }
    }
}
