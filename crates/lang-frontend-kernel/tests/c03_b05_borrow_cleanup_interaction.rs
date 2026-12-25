//! C03 + B05 交叉契约测试：`ownership`（借用活性、四类 `BorrowKind`、`BindOwn`、`Transfer`、
//! `CallSharedFieldOwn`、不透明 `Inout`）与 `cleanup`（`dag_flags`、`flow_flags`、`plan`、`verify`）
//! 在分支、提前返回、嵌套作用域与循环回边下的联动语义。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    Action, FlowFlagPlan, OwnerResources, ResourceId, dag_flags, flow_flags, plan, verify,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BlockId, BorrowKind, Edge, Field, Input, Local, LocalId, Mode, Op, Parameter,
    Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow};

const SITE: Span = Span { start: 1, end: 2 };
const SITE2: Span = Span { start: 2, end: 3 };

fn mk_arg(local: LocalId) -> Argument {
    Argument {
        local,
        span: SITE,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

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

fn owned_local(ty: usize, mutable: bool, scoped: bool) -> Local {
    Local {
        ty,
        mutable,
        scoped,
        root: Root::Owned,
    }
}

/// 精简运行时标志模拟器：校验零双析构、零泄漏、标志与存活同步及词法逆声明序。
fn simulate_flow_plan(input: &Input, fp: &FlowFlagPlan, trace: &[BlockId]) -> Vec<Action> {
    let mut live: BTreeMap<LocalId, ResourceId> = BTreeMap::new();
    let mut flags: BTreeMap<LocalId, bool> = fp.flags.iter().map(|&l| (l, false)).collect();

    let should_drop = |slot: &OwnerResources, flags: &BTreeMap<LocalId, bool>| -> bool {
        slot.always_owned || *flags.get(&slot.owner).expect("flag tracked")
    };

    for &bid in trace {
        let block = &input.blocks[bid];
        let writes = fp.writes.get(&bid).map(Vec::as_slice).unwrap_or(&[]);
        for (idx, stmt) in block.statements.iter().enumerate() {
            for map in [
                &fp.overwrites,
                &fp.immediate.overwrites,
                &fp.storage_ends,
                &fp.immediate.storage_ends,
            ] {
                if let Some(slot) = map.get(&(bid, idx))
                    && should_drop(slot, &flags)
                {
                    let res = live
                        .remove(&slot.owner)
                        .expect("cleanup must not drop an empty slot");
                    assert!(slot.origins.contains(&res));
                }
            }

            match &stmt.op {
                Op::StorageLive(_)
                | Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_)
                | Op::Write(_)
                | Op::MoveComponent { .. }
                | Op::Escape(_)
                | Op::ThreadCapture { .. } => {}
                Op::StorageDead(l) => assert!(!live.contains_key(l)),
                Op::Init(l) | Op::ReplaceFresh(l) => {
                    assert!(!live.contains_key(l));
                    live.insert(
                        *l,
                        ResourceId {
                            block: bid,
                            init_index: idx,
                        },
                    );
                }
                Op::Move(l) | Op::MoveCapture(l) => {
                    assert!(live.remove(l).is_some());
                }
                Op::ReplaceFrom { source, to } => {
                    if source.local != *to {
                        let rhs = live.remove(&source.local).unwrap();
                        assert!(!live.contains_key(to));
                        live.insert(*to, rhs);
                    }
                }
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                    let rhs = live.remove(from).unwrap();
                    assert!(!live.contains_key(to));
                    live.insert(*to, rhs);
                }
                Op::CallUnit {
                    callee, arguments, ..
                } => {
                    for (p, a) in input.callees[*callee].iter().zip(arguments) {
                        if p.mode == Mode::Own {
                            assert!(live.remove(&a.local).is_some());
                        }
                    }
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => {
                    for (p, a) in input.callees[*callee].iter().zip(arguments) {
                        if p.mode == Mode::Own {
                            assert!(live.remove(&a.local).is_some());
                        }
                    }
                }
            }

            for fw in writes.iter().filter(|w| w.statement == idx) {
                *flags.get_mut(&fw.owner).unwrap() = fw.owned;
            }
            for (&owner, &flag) in &flags {
                assert_eq!(flag, live.contains_key(&owner));
            }
        }
    }

    let last = *trace.last().unwrap();
    let mut ret_lex = Vec::new();
    if let Some(slots) = fp.returns.get(&last) {
        let mut prev: Option<LocalId> = None;
        for slot in slots {
            if let Some(p) = prev {
                assert!(p > slot.owner);
            }
            prev = Some(slot.owner);
            if should_drop(slot, &flags) {
                let res = live.remove(&slot.owner).expect("return double-drop");
                assert!(slot.origins.contains(&res));
                ret_lex.push(Action {
                    owner: slot.owner,
                    resource: res,
                });
            }
        }
    }
    if let Some(slots) = fp.immediate.returns.get(&last) {
        for slot in slots {
            if should_drop(slot, &flags) {
                let res = live
                    .remove(&slot.owner)
                    .expect("immediate return double-drop");
                assert!(slot.origins.contains(&res));
            }
        }
    }
    assert!(live.is_empty(), "resource leak at return: {live:?}");
    ret_lex
}

#[test]
fn c03_b05_active_borrows_block_move_replace_and_storage_dead_until_closed() {
    let borrow_kinds = [
        BorrowKind::Shared,
        BorrowKind::Exclusive,
        BorrowKind::Reserved,
        BorrowKind::IterationSource,
    ];

    for kind in borrow_kinds {
        for conflict_op in [Op::Move(0), Op::ReplaceFresh(0), Op::StorageDead(0)] {
            let scoped = matches!(conflict_op, Op::StorageDead(_));
            let mut open_ops = Vec::new();
            if scoped {
                open_ops.push(Op::StorageLive(0));
            }
            open_ops.push(Op::Init(0));
            open_ops.push(Op::BorrowOpen {
                borrow: 0,
                source: mk_arg(0),
                tail: Box::new([]),
                kind,
            });
            open_ops.push(conflict_op.clone());
            open_ops.push(Op::BorrowClose(0));

            let bad_input = Input {
                source_len: 4,
                types: vec![TypeClass::LexicalResource],
                locals: vec![owned_local(0, true, scoped)],
                callees: vec![],
                entry: 0,
                blocks: vec![mk_block(open_ops, Edge::Return)],
            };
            assert!(
                check_flow(bad_input.clone()).is_err(),
                "active borrow {kind:?} must reject {conflict_op:?}"
            );
            assert!(
                dag_flags(&bad_input).is_err(),
                "dag_flags must reject borrow-violating graph for {kind:?} + {conflict_op:?}"
            );
            assert!(
                flow_flags(&bad_input).is_err(),
                "flow_flags must reject borrow-violating graph for {kind:?} + {conflict_op:?}"
            );

            // 在 BorrowClose 之后再执行同一操作：ownership 与 cleanup 都应接受。
            let mut ok_ops = Vec::new();
            if scoped {
                ok_ops.push(Op::StorageLive(0));
            }
            ok_ops.push(Op::Init(0));
            ok_ops.push(Op::BorrowOpen {
                borrow: 0,
                source: mk_arg(0),
                tail: Box::new([]),
                kind,
            });
            if matches!(kind, BorrowKind::Shared | BorrowKind::Exclusive) {
                ok_ops.push(Op::BorrowUse(0));
            }
            ok_ops.push(Op::BorrowClose(0));
            ok_ops.push(conflict_op);

            let ok_input = Input {
                source_len: 4,
                types: vec![TypeClass::LexicalResource],
                locals: vec![owned_local(0, true, scoped)],
                callees: vec![],
                entry: 0,
                blocks: vec![mk_block(ok_ops, Edge::Return)],
            };
            assert_eq!(check_flow(ok_input.clone()), Ok(()));
            // 显式 BorrowOpen 仅由 check_flow 支持，验证无借用局部后的清理图与闭借后的行为边界：
            assert!(
                matches!(dag_flags(&ok_input), Err(Failure::Unsupported(_))),
                "cleanup flags reject explicit borrow locals as out-of-scope"
            );
        }
    }
}

#[test]
fn c03_b05_bind_own_transfer_and_call_shared_field_own_with_early_returns() {
    // types[0] = LexicalResource, types[1] = Copyable (field type)
    let copy_field = Field {
        owner: 0,
        ty: 1,
        span: SITE2,
    };
    // locals:
    // 0: LexicalResource (unscoped, mutable)
    // 1: LexicalResource (unscoped, mutable)
    // 2: LexicalResource (scoped, immutable — BindOwn target)
    // 3: LexicalResource (unscoped, mutable — Transfer target)
    let input = Input {
        source_len: 4,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        locals: vec![
            owned_local(0, true, false),
            owned_local(0, true, false),
            owned_local(0, false, true),
            owned_local(0, true, false),
        ],
        callees: vec![vec![
            Parameter {
                ty: 1,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
        ]],
        entry: 0,
        blocks: vec![
            mk_block(vec![Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
            // 提前返回臂：借用 0 的 Copyable 字段同时 Own 交付 1
            Block {
                statements: vec![Statement {
                    op: Op::CallSharedFieldOwn {
                        callee: 0,
                        arguments: [
                            mk_arg(0),
                            Argument {
                                local: 1,
                                span: SITE2,
                                field: None,
                                element: None,
                                receiver: false,
                                name: None,
                            },
                        ],
                        field: copy_field,
                    },
                    span: Span { start: 0, end: 4 },
                }],
                edge: Edge::Return,
                span: Span { start: 0, end: 4 },
            },
            // 穿透臂：StorageLive(2) -> BindOwn(1 -> 2) -> Transfer(0 -> 3) -> StorageDead(2) -> Return
            mk_block(
                vec![
                    Op::StorageLive(2),
                    Op::BindOwn { from: 1, to: 2 },
                    Op::Transfer { from: 0, to: 3 },
                    Op::StorageDead(2),
                ],
                Edge::Return,
            ),
        ],
    };

    assert_eq!(check_flow(input.clone()), Ok(()));
    let fp_dag = dag_flags(&input).expect("dag_flags should succeed");
    let fp_flow = flow_flags(&input).expect("flow_flags should succeed");
    assert_eq!(fp_dag, fp_flow);

    // 路径 [0, 1]：仅剩 local 0 需要清理
    let drops_early = simulate_flow_plan(&input, &fp_dag, &[0, 1]);
    assert_eq!(
        drops_early,
        vec![Action {
            owner: 0,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        }]
    );

    // 路径 [0, 2]：local 2 在 StorageDead 析构，返回时仅剩 local 3（持有原 local 0 的实例）
    let drops_fall = simulate_flow_plan(&input, &fp_dag, &[0, 2]);
    assert_eq!(
        drops_fall,
        vec![Action {
            owner: 3,
            resource: ResourceId {
                block: 0,
                init_index: 0,
            },
        }]
    );
}

#[test]
fn c03_b05_nested_scoped_locals_in_loop_with_mixed_pure_move_only() {
    // 循环内嵌两层作用域：outer scoped LexicalResource (1) + inner scoped PureMoveOnly (2)，
    // 以及循环外 LexicalResource (0)。
    let input = Input {
        source_len: 4,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        locals: vec![
            owned_local(0, true, false),
            owned_local(0, true, true),
            owned_local(1, true, true),
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![
            mk_block(vec![Op::Init(0)], Edge::Goto(1)),
            mk_block(vec![], Edge::Branch(2, 6)),
            mk_block(
                vec![
                    Op::StorageLive(1),
                    Op::Init(1),
                    Op::StorageLive(2),
                    Op::Init(2),
                ],
                Edge::Branch(3, 4),
            ),
            // 分支 A：移出纯移动槽 2，并用 1 覆盖循环外 0
            mk_block(
                vec![
                    Op::Move(2),
                    Op::ReplaceFrom {
                        source: mk_arg(1),
                        to: 0,
                    },
                ],
                Edge::Goto(5),
            ),
            // 分支 B：保留 1 与 2 到 StorageDead
            mk_block(vec![], Edge::Goto(5)),
            mk_block(vec![Op::StorageDead(2), Op::StorageDead(1)], Edge::Goto(1)),
            mk_block(vec![], Edge::Return),
        ],
    };

    assert_eq!(check_flow(input.clone()), Ok(()));
    let fp = flow_flags(&input).expect("flow_flags on nested loop scopes");
    assert!(fp.flags.contains(&1));
    assert!(fp.flags.contains(&2));
    assert_eq!(
        fp.storage_ends
            .values()
            .map(|s| s.owner)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([1])
    );
    assert_eq!(
        fp.immediate
            .storage_ends
            .values()
            .map(|s| s.owner)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([2])
    );

    // 模拟 0、1、2、3 轮混合分支轨迹，验证零双析构、零泄漏
    for trace in [
        vec![0, 1, 6],
        vec![0, 1, 2, 3, 5, 1, 6],
        vec![0, 1, 2, 4, 5, 1, 2, 3, 5, 1, 6],
        vec![0, 1, 2, 3, 5, 1, 2, 4, 5, 1, 2, 3, 5, 1, 6],
    ] {
        let drops = simulate_flow_plan(&input, &fp, &trace);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].owner, 0);
    }
}

#[test]
fn c03_b05_opaque_inout_call_boundary_between_ownership_and_cleanup() {
    let call_inout = Op::CallUnit {
        callee: 0,
        reserved_receiver: false,
        arguments: vec![mk_arg(0)],
    };

    // 可达不透明 inout：ownership 接受，但 cleanup（plan/verify/dag_flags/flow_flags）统一拒绝为 Unsupported
    let reachable_inout = Input {
        source_len: 4,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(0, true, false)],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Inout,
        }]],
        entry: 0,
        blocks: vec![mk_block(
            vec![Op::Init(0), call_inout.clone()],
            Edge::Return,
        )],
    };
    assert_eq!(check_flow(reachable_inout.clone()), Ok(()));
    let checked = analyze(validate(reachable_inout.clone()).unwrap()).unwrap();
    assert!(matches!(plan(&checked), Err(Failure::Unsupported(_))));
    assert!(matches!(
        verify(&checked, &BTreeMap::new()),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        dag_flags(&reachable_inout),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        flow_flags(&reachable_inout),
        Err(Failure::Unsupported(_))
    ));

    // 不可达块中的不透明 inout：不影响可达路径的 ownership 与 cleanup
    let unreachable_inout = Input {
        source_len: 4,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local(0, true, false)],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Inout,
        }]],
        entry: 0,
        blocks: vec![
            mk_block(vec![Op::Init(0)], Edge::Return),
            mk_block(vec![Op::Init(0), call_inout], Edge::Return),
        ],
    };
    assert_eq!(check_flow(unreachable_inout.clone()), Ok(()));
    let fp = dag_flags(&unreachable_inout).expect("unreachable inout must not poison cleanup");
    assert_eq!(fp, flow_flags(&unreachable_inout).unwrap());
    let checked_ok = analyze(validate(unreachable_inout.clone()).unwrap()).unwrap();
    let exact = plan(&checked_ok).unwrap();
    assert_eq!(verify(&checked_ok, &exact), Ok(()));
    assert_eq!(
        simulate_flow_plan(&unreachable_inout, &fp, &[0]),
        exact[&vec![0]]
    );
}
