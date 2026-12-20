//! `ownership` 的单元测试（自 `ownership.rs` 迁出，内容不变）。
use super::*;
use crate::graph::validate;
use crate::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use std::rc::Rc;

fn span(start: usize) -> Span {
    Span {
        start,
        end: start + 1,
    }
}

fn block(ops: &[(Op, usize)], edge: Edge) -> Block {
    Block {
        statements: ops
            .iter()
            .map(|(op, pos)| Statement {
                op: op.clone(),
                span: match op {
                    Op::CallUnit { arguments, .. } => Span {
                        start: *pos,
                        end: arguments.last().map_or(*pos + 1, |arg| arg.span.end + 1),
                    },
                    _ => span(*pos),
                },
            })
            .collect(),
        edge,
        span: span(0),
    }
}

fn check(blocks: Vec<Block>) -> Result<Checked, Failure> {
    check_calls(blocks, &[], false)
}

fn call(callee: usize, args: &[(usize, usize)]) -> Op {
    Op::CallUnit {
        callee,
        reserved_receiver: false,
        arguments: args
            .iter()
            .map(|&(local, pos)| Argument {
                local,
                span: span(pos),
                field: None,
                receiver: false,
                name: None,
            })
            .collect(),
    }
}

fn check_calls(
    blocks: Vec<Block>,
    signatures: &[&[Mode]],
    mutable: bool,
) -> Result<Checked, Failure> {
    let graph = validate(Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable
            };
            2
        ],
        callees: signatures
            .iter()
            .map(|modes| {
                modes
                    .iter()
                    .map(|&mode| Parameter { ty: 0, mode })
                    .collect()
            })
            .collect(),
        entry: 0,
        blocks,
    })?;
    analyze(graph)
}

// 根槽 0 默认开放，显式寿命槽 1 即便没有任何标记也从关闭状态进入。
fn scoped_input(blocks: Vec<Block>) -> Input {
    Input {
        source_len: 100,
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
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared
            };
            2
        ]],
        entry: 0,
        blocks,
    }
}

#[test]
fn pure_move_only_values_have_no_trace_events_or_return_plan_eligibility() {
    let mut input = scoped_input(vec![block(&[(Op::Init(0), 1)], Edge::Return)]);
    input.types.push(TypeClass::PureMoveOnly);
    input.locals[0].ty = 1;
    assert_eq!(check_flow(input.clone()), Ok(()));
    assert!(matches!(
        validate(input.clone()),
        Err(Failure::Unsupported(_))
    ));
    use crate::cleanup::trace;
    assert_eq!(trace::replay(&input, &[0]), Ok(vec![]));
    assert_eq!(trace::all_returns(&input), Ok([(vec![0], vec![])].into()));
    for class in [TypeClass::Copyable, TypeClass::Unknown, TypeClass::Error] {
        input.types[1] = class;
        assert!(matches!(
            trace::replay(&input, &[0]),
            Err(Failure::Unsupported(_))
        ));
        assert!(matches!(
            trace::all_returns(&input),
            Err(Failure::Unsupported(_))
        ));
        // `check_flow` 自 K4 起接纳 Copyable 局部，只拒绝类别未定的局部。
        assert_eq!(
            matches!(check_flow(input.clone()), Err(Failure::Unsupported(_))),
            class != TypeClass::Copyable
        );
    }
    input.blocks.push(block(&[(Op::Move(9), 5)], Edge::Return));
    assert!(matches!(check_flow(input), Err(Failure::Invalid(_))));
}

#[test]
fn joins_share_unchanged_facts_and_detach_only_when_the_lattice_grows() {
    let input = scoped_input(vec![]);
    let empty = FlowState::entry(&input);
    let mut joined = None;
    assert!(merge(&mut joined, &empty));
    assert!(Rc::ptr_eq(&joined.as_ref().unwrap().values, &empty.values));
    let mut full = empty.clone();
    set_slot(&mut full.values, 0, Availability::Present);
    assert!(merge(&mut joined, &full));
    let stable = joined.as_ref().unwrap().clone();
    assert!(stable.values[0] == Availability::Maybe);
    assert!(empty.values[0] == Availability::Empty);
    assert!(Rc::ptr_eq(&stable.storage, &empty.storage));
    // 已吸收的分支再次进入队列时，保留原先共享的收敛结果。
    assert!(!merge(&mut joined, &empty));
    assert!(Rc::ptr_eq(&stable.values, &joined.unwrap().values));
}

#[test]
fn a_join_must_merge_storage_even_when_the_value_changed() {
    let closed = FlowState::entry(&scoped_input(vec![]));
    let mut initialized = closed.clone();
    set_slot(&mut initialized.storage, 1, Availability::Present);
    set_slot(&mut initialized.values, 1, Availability::Present);

    // 一臂开启并初始化局部，另一臂未进入该作用域。两种事实都必须合流。
    let mut joined = Some(closed);
    assert!(merge(&mut joined, &initialized));
    let joined = joined.unwrap();
    assert!(joined.values[1] == Availability::Maybe);
    assert!(joined.storage[1] == Availability::Maybe);
}

#[test]
fn closed_storage_prohibits_each_operand_even_without_a_lifetime_marker() {
    for access in [
        Op::Init(1),
        Op::Move(1),
        Op::ThreadCapture {
            local: 1,
            transferable: true,
        },
        Op::Transfer { from: 1, to: 0 },
        Op::Transfer { from: 0, to: 1 },
        call(0, &[(0, 31), (1, 32)]),
    ] {
        let ops = [(access, 30)];
        let cfg = scoped_input(vec![block(&ops, Edge::Return)]);
        assert!(
            matches!(check_flow(cfg), Err(Failure::Invalid(_))),
            "{ops:?}"
        );
    }
}

#[test]
fn open_and_closed_empty_storage_at_a_join_does_not_authorize_access_or_return() {
    for ops in [
        vec![(Op::Init(1), 40), (Op::StorageDead(1), 41)],
        vec![(Op::StorageLive(1), 40), (Op::StorageDead(1), 41)],
        vec![(Op::StorageDead(1), 40)],
        vec![],
    ] {
        let cfg = scoped_input(vec![
            block(&[], Edge::Branch(1, 2)),
            block(&[(Op::StorageLive(1), 10)], Edge::Goto(3)),
            block(&[], Edge::Goto(3)),
            block(&ops, Edge::Return),
        ]);
        assert!(
            matches!(check_flow(cfg), Err(Failure::Invalid(_))),
            "{ops:?}"
        );
    }
}

#[test]
fn closing_an_open_maybe_initialized_slot_allows_each_loop_iteration_to_reopen_it() {
    let cfg = scoped_input(vec![
        block(&[], Edge::Branch(1, 4)),
        block(&[(Op::StorageLive(1), 10)], Edge::Branch(2, 3)),
        block(&[(Op::Init(1), 20)], Edge::Goto(3)),
        block(&[(Op::StorageDead(1), 30)], Edge::Goto(0)),
        block(&[], Edge::Return),
    ]);
    assert_eq!(check_flow(cfg), Ok(()));

    // 首轮开启合法；该回边绕过关闭操作，第二轮会重复开启。
    let missing_close = scoped_input(vec![
        block(&[], Edge::Branch(1, 2)),
        block(&[(Op::StorageLive(1), 10)], Edge::Goto(1)),
        block(&[], Edge::Return),
    ]);
    assert!(matches!(
        check_flow(missing_close),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn only_reachable_storage_markers_exceed_return_only_cleanup_profile() {
    let life = [(Op::StorageLive(1), 10), (Op::StorageDead(1), 11)];
    let cfg = scoped_input(vec![block(&life, Edge::Return)]);
    assert!(matches!(
        validate(cfg).and_then(analyze),
        Err(Failure::Unsupported(_))
    ));

    let unreachable = scoped_input(vec![block(&[], Edge::Return), block(&life, Edge::Return)]);
    assert!(validate(unreachable).and_then(analyze).is_ok());
    // 非法引用和对根槽的边界操作在不可达块也属于输入结构错误。
    for id in [0, 2] {
        for marker in [Op::StorageLive(id), Op::StorageDead(id)] {
            let cfg = scoped_input(vec![
                block(&life, Edge::Return),
                block(&[(marker, 20)], Edge::Return),
            ]);
            assert!(matches!(check_flow(cfg.clone()), Err(Failure::Invalid(_))));
            assert!(matches!(
                validate(cfg).and_then(analyze),
                Err(Failure::Invalid(_))
            ));
        }
    }
}

#[test]
fn simultaneous_borrows_allow_repeated_shared_and_independent_inout_then_release() {
    use Mode::{Inout, Own, Shared};
    let ops = [
        (Op::Init(0), 1),
        (Op::Init(1), 2),
        (call(0, &[(0, 15), (1, 16), (0, 17)]), 10),
        (call(1, &[(0, 25)]), 20),
        (call(2, &[(0, 35), (1, 36)]), 30),
        (Op::Init(0), 40),
        (Op::Init(1), 41),
    ];
    check_calls(
        vec![block(&ops, Edge::Return)],
        &[&[Shared, Inout, Shared], &[Inout], &[Own, Own]],
        true,
    )
    .unwrap();
}

#[test]
fn conflicts_point_at_argument_and_earliest_overlapping_loan() {
    use Mode::{Inout, Own, Shared};
    for (modes, args, conflict) in [
        (
            vec![Shared, Shared, Inout],
            vec![(0, 11), (0, 12), (0, 19)],
            11,
        ),
        (vec![Shared, Own], vec![(0, 11), (0, 19)], 11),
        (vec![Inout, Own], vec![(0, 11), (0, 19)], 11),
        (vec![Inout, Shared], vec![(0, 11), (0, 19)], 11),
        (vec![Inout, Inout], vec![(0, 11), (0, 19)], 11),
    ] {
        let ops = [(Op::Init(0), 1), (call(0, &args), 10)];
        assert_eq!(
            check_calls(vec![block(&ops, Edge::Return)], &[&modes], true).unwrap_err(),
            Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: span(19),
                conflict: Some(span(conflict))
            }
        );
    }
}

#[test]
fn move_in_one_arm_reaches_every_argument_mode_after_join() {
    use Mode::{Inout, Own, Shared};
    for (mode, code) in [
        (Inout, "LOAN_UNAVAILABLE"),
        (Shared, "LOAN_UNAVAILABLE"),
        (Own, "MOVE_UNAVAILABLE"),
    ] {
        let blocks = vec![
            block(&[(Op::Init(1), 1)], Edge::Branch(1, 2)),
            block(&[(call(0, &[(1, 11)]), 10)], Edge::Goto(3)),
            block(&[], Edge::Goto(3)),
            block(&[(call(1, &[(1, 31)]), 30)], Edge::Return),
        ];
        assert_eq!(
            check_calls(blocks, &[&[Own], &[mode]], true).unwrap_err(),
            Failure::Reject {
                code,
                local: 1,
                span: span(31),
                conflict: None
            }
        );
    }
}

#[test]
fn immutable_inout_has_priority_and_diagnostics_use_argument_positions() {
    use Mode::{Inout, Own, Shared};
    let ops = [(Op::Move(0), 50), (call(0, &[(1, 21)]), 20)];
    assert_eq!(
        check_calls(vec![block(&ops, Edge::Return)], &[&[Inout]], false).unwrap_err(),
        Failure::Reject {
            code: "LOAN_IMMUTABLE",
            local: 1,
            span: span(21),
            conflict: None
        }
    );
    let ops = [(Op::Init(0), 1), (call(0, &[(0, 11), (0, 15)]), 10)];
    assert_eq!(
        check_calls(vec![block(&ops, Edge::Return)], &[&[Own, Shared]], true).unwrap_err(),
        Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(15),
            conflict: None
        }
    );
}

#[test]
fn different_initializers_on_both_arms_allow_a_transfer_after_the_join() {
    let checked = check(vec![
        block(&[], Edge::Branch(1, 2)),
        block(&[(Op::Init(0), 10)], Edge::Goto(3)),
        block(&[(Op::Init(0), 20)], Edge::Goto(3)),
        block(&[(Op::Transfer { from: 0, to: 1 }, 30)], Edge::Goto(4)),
        block(&[(Op::Move(1), 40), (Op::Init(0), 41)], Edge::Return),
    ])
    .unwrap();
    assert_eq!(checked.graph().input().blocks.len(), 5);
}

#[test]
fn consuming_on_one_arm_rejects_both_kinds_of_read_at_the_join() {
    for read in [Op::Move(0), Op::Transfer { from: 0, to: 1 }] {
        let result = check(vec![
            block(&[(Op::Init(0), 1)], Edge::Branch(2, 1)),
            block(&[(Op::Move(0), 10)], Edge::Goto(3)),
            block(&[], Edge::Goto(3)),
            block(&[(read, 39)], Edge::Return),
        ]);
        assert_eq!(
            result.unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 0,
                span: span(39),
                conflict: None,
            }
        );
    }
}

#[test]
fn either_arm_holding_the_destination_forbids_writing_at_the_join() {
    for write in [Op::Init(1), Op::Transfer { from: 0, to: 1 }] {
        let result = check(vec![
            block(&[(Op::Init(0), 1)], Edge::Branch(1, 2)),
            block(&[], Edge::Goto(3)),
            block(&[(Op::Init(1), 20)], Edge::Goto(3)),
            block(&[(write, 39)], Edge::Return),
        ]);
        assert!(matches!(result, Err(Failure::Invalid(_))));
    }
}

#[test]
fn transfer_recovery_from_an_empty_source_leaves_destination_empty() {
    let ops = [(Op::Transfer { from: 0, to: 1 }, 1), (Op::Init(1), 3)];
    assert_eq!(
        check(vec![block(&ops, Edge::Return)]).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: span(1),
            conflict: None
        }
    );
}

#[test]
fn transfer_recovery_from_a_maybe_source_preserves_both_path_outcomes() {
    let after_transfer = |op| {
        vec![
            block(&[], Edge::Branch(1, 2)),
            block(&[(Op::Init(0), 5)], Edge::Goto(3)),
            block(&[], Edge::Goto(3)),
            block(&[(Op::Transfer { from: 0, to: 1 }, 40)], Edge::Goto(4)),
            block(&[(op, 20)], Edge::Return),
        ]
    };
    // 后执行的 Move 源码位置在前，用首诊断验证目标并非必定可用。
    assert_eq!(
        check(after_transfer(Op::Move(1))).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(20),
            conflict: None
        }
    );
    assert!(matches!(
        check(after_transfer(Op::Init(1))),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn first_rejection_uses_source_order_and_invalid_graphs_take_precedence() {
    for edge in [Edge::Branch(1, 2), Edge::Branch(2, 1)] {
        let branches = |right: &[(Op, usize)]| {
            vec![
                block(&[], edge),
                block(&[(Op::Move(0), 50)], Edge::Return),
                block(right, Edge::Return),
            ]
        };
        assert_eq!(
            check(branches(&[(Op::Move(1), 10)])).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(10),
                conflict: None,
            }
        );
        assert!(matches!(
            check(branches(&[(Op::Init(0), 60), (Op::Init(0), 61)])),
            Err(Failure::Invalid(_))
        ));
    }
}

#[test]
fn entry_slots_and_transferred_sources_are_unavailable() {
    for ops in [
        vec![(Op::Move(1), 60)],
        vec![
            (Op::Init(1), 10),
            (Op::Transfer { from: 1, to: 0 }, 20),
            (Op::Move(1), 60),
        ],
    ] {
        assert_eq!(
            check(vec![block(&ops, Edge::Return)]).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(60),
                conflict: None,
            }
        );
    }
}

/// 实参区间包住捕获的首次引用，交付检查在所有捕获形成后才发生。
fn thread_capture_input(formation: &[(Op, usize)], transferable: bool) -> Input {
    let mut body = block(formation, Edge::Return);
    body.statements.push(Statement {
        op: Op::ThreadCapture {
            local: 0,
            transferable,
        },
        span: Span { start: 20, end: 50 },
    });
    scoped_input(vec![body])
}

#[test]
fn thread_capture_checks_the_argument_without_rereading_the_moved_source() {
    let formation = [(Op::Init(0), 1), (Op::Move(0), 30)];
    let input = thread_capture_input(&formation, false);
    let expected = Err(Failure::Reject {
        code: "NON_TRANSFERABLE",
        local: 0,
        span: Span { start: 20, end: 50 },
        conflict: None,
    });
    assert_eq!(check_flow(input.clone()), expected);
    assert_eq!(check_flow_in_loop_order(input, &[], &[]), expected);

    let mut allowed = thread_capture_input(&formation, true);
    assert_eq!(check_flow(allowed.clone()), Ok(()));
    allowed.blocks[0].statements.push(Statement {
        op: Op::Move(0),
        span: span(60),
    });
    assert_eq!(
        check_flow(allowed.clone()),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: span(60),
            conflict: None,
        })
    );
    allowed.types[0] = TypeClass::Copyable;
    assert_eq!(check_flow(allowed), Ok(()));
}

#[test]
fn thread_capture_preserves_formation_errors_even_on_another_capture() {
    let mut input = thread_capture_input(
        &[(Op::Init(0), 1), (Op::Move(0), 30), (Op::Move(1), 40)],
        false,
    );
    input.locals[1].scoped = false;
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(40),
            conflict: None,
        })
    );

    let borrow = Op::BorrowOpen {
        borrow: 0,
        source: Argument {
            local: 0,
            span: span(5),
            field: None,
            receiver: false,
            name: None,
        },
        exclusive: false,
    };
    let mut input =
        thread_capture_input(&[(Op::Init(0), 1), (borrow, 5), (Op::Move(0), 30)], false);
    input.blocks[0].statements.push(Statement {
        op: Op::BorrowClose(0),
        span: span(60),
    });
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(30),
            conflict: Some(span(5)),
        })
    );
}

#[test]
fn thread_capture_only_checks_reachable_flow_but_validates_all_references() {
    let mut input = thread_capture_input(&[(Op::Init(0), 1), (Op::Move(0), 30)], false);
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        validate(input.clone()),
        Err(Failure::Unsupported(_))
    ));
    input.blocks.insert(0, block(&[], Edge::Return));
    assert_eq!(check_flow(input.clone()), Ok(()));
    input.blocks[1].statements[2].op = Op::ThreadCapture {
        local: 2,
        transferable: true,
    };
    assert!(matches!(check_flow(input), Err(Failure::Invalid(_))));
}

/// T2 有界穷举实测：在所有生成的带回边 4 块 2 槽（含显式存储寿命）CFG 上，
/// 直接计量 `graph::flow_entries` 实际触发的块转移次数 `transfers`，
/// 断言严格满足 `transfers <= reachable_blocks * (1 + 2 * S)`。
#[test]
fn t2_worklist_transfer_count_respects_b_times_1_plus_2s_bound() {
    let body_ops: Vec<Vec<(Op, usize)>> = vec![
        vec![],
        vec![(Op::Init(0), 10)],
        vec![(Op::Move(0), 10)],
        vec![(Op::ReplaceFresh(0), 10)],
        vec![(Op::StorageLive(1), 10)],
        vec![(Op::StorageLive(1), 10), (Op::Init(1), 12)],
        vec![(Op::StorageDead(1), 10)],
        vec![
            (Op::StorageLive(1), 10),
            (Op::Init(1), 12),
            (Op::StorageDead(1), 14),
        ],
    ];

    let mut tested = 0usize;
    let mut max_transfers = 0usize;
    for h_op in &[vec![], vec![(Op::Init(0), 1)]] {
        for b1 in &body_ops {
            for b2 in &body_ops {
                let input = scoped_input(vec![
                    block(h_op, Edge::Branch(1, 2)),
                    block(b1, Edge::Branch(0, 3)),
                    block(b2, Edge::Branch(1, 3)),
                    block(&[], Edge::Return),
                ]);
                if validate_flow_input(&input).is_err() {
                    continue;
                }
                let mut transfers = 0usize;
                let incoming = crate::graph::flow_entries(
                    &input,
                    FlowState::entry(&input),
                    |id, state| {
                        transfers += 1;
                        transfer_block(&input, &input.blocks[id], state, None).map(|_| ())
                    },
                    merge,
                )
                .expect("flow_entries succeeds on structurally valid CFG");
                let reachable_blocks = incoming.iter().filter(|s| s.is_some()).count();
                let bound = reachable_blocks * (1 + 2 * input.locals.len());
                assert!(
                    transfers <= bound,
                    "T2 bound violated: transfers={transfers} > B*(1+2S)={bound} (B={reachable_blocks}, S={})",
                    input.locals.len()
                );
                // Post-convergence fixed-point soundness: one more pass across every reachable
                // edge must not grow any successor entry state.
                for (id, entry_state) in incoming.iter().enumerate() {
                    let Some(mut out) = entry_state.clone() else {
                        continue;
                    };
                    transfer_block(&input, &input.blocks[id], &mut out, None)
                        .expect("post-convergence transfer succeeds");
                    for succ in input.blocks[id].edge.successors() {
                        let mut succ_state = incoming[succ].clone();
                        assert!(
                            !merge(&mut succ_state, &out),
                            "T2 fixed-point violated on edge {id} -> {succ}: flow_entries stopped early"
                        );
                    }
                }
                max_transfers = max_transfers.max(transfers);
                tested += 1;
            }
        }
    }
    assert_eq!(tested, 2 * body_ops.len() * body_ops.len());
    assert!(
        max_transfers > 4,
        "expected multi-pass worklist convergence, got max_transfers={max_transfers}"
    );
}
