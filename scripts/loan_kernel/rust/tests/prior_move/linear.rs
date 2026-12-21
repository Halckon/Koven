use super::{block, fixture, site};
use lang_frontend_kernel::{
    Failure,
    input::{Argument, Edge, Field, Mode, Op::*, Parameter, Span, TypeClass},
    ownership::{check_flow, linear_diagnostics, unique_prior_move},
};

fn arg(local: usize, start: usize) -> Argument {
    Argument {
        local,
        span: Span {
            start,
            end: start + 1,
        },
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn two_field_calls_keep_each_consumption_even_when_the_second_read_fails() {
    let call = |borrow, own, start| CallSharedFieldOwn {
        callee: 0,
        arguments: [arg(borrow, start), arg(own, start + 1)],
        field: Field {
            owner: 0,
            ty: 1,
            span: site(1),
        },
    };
    let mut cfg = fixture(vec![block(
        &[
            (Init(0), 4),
            (Init(1), 6),
            (call(0, 1, 10), 10),
            (call(1, 0, 14), 14),
            (Move(0), 20),
            (Move(1), 20),
        ],
        Edge::Return,
    )]);
    cfg.types.push(TypeClass::Copyable);
    cfg.callees.push(vec![
        Parameter {
            ty: 1,
            mode: Mode::Shared,
        },
        Parameter {
            ty: 0,
            mode: Mode::Own,
        },
    ]);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.statement, e.code, e.local, e.span, e.prior_move))
            .collect::<Vec<_>>(),
        [
            (
                3,
                "LOAN_UNAVAILABLE",
                1,
                arg(1, 14).span,
                Some(arg(1, 11).span)
            ),
            (4, "MOVE_UNAVAILABLE", 0, site(20), Some(arg(0, 15).span)),
            (5, "MOVE_UNAVAILABLE", 1, site(20), Some(arg(1, 11).span)),
        ]
    );
    assert!(errors.iter().all(|e| e.conflict.is_none()));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 1,
            span: arg(1, 14).span,
            conflict: None,
        })
    );
}

#[test]
fn failed_handoffs_do_not_invent_or_overwrite_a_prior_move() {
    let mut cfg = fixture(vec![block(
        &[
            (Init(0), 1),
            (Init(1), 3),
            (Move(1), 5),
            (ReplaceFresh(1), 7),
            (
                CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![arg(1, 10), arg(1, 11)],
                },
                10,
            ),
            (Move(1), 2),
            (Move(1), 12),
            (Move(0), 14),
            (Move(0), 14),
            (Move(0), 14),
        ],
        Edge::Return,
    )]);
    cfg.callees.push(
        [Mode::Shared, Mode::Own]
            .map(|mode| Parameter { ty: 0, mode })
            .into(),
    );
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(errors.len(), 4);
    assert_eq!(
        (errors[0].code, errors[0].conflict, errors[0].prior_move),
        ("LOAN_CONFLICT", Some(arg(1, 10).span), None)
    );
    // 冲突没有移走值。只有调用后成功的那次移动能解释再次使用。
    assert_eq!(
        (errors[1].span, errors[1].code, errors[1].prior_move),
        (site(12), "MOVE_UNAVAILABLE", Some(site(2)))
    );
    assert_eq!((errors[2].statement, errors[3].statement), (8, 9));
    assert!(errors[2..].iter().all(|e| e.prior_move == Some(site(14))));
    // 同块检查和跨块传播都保留原恢复，按源码区间选到调用后的第一次移动。
    let first = Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 1,
        span: site(2),
        conflict: None,
    });
    assert_eq!(check_flow(cfg.clone()), first);
    let mut tail = block(&[], Edge::Return);
    tail.statements = cfg.blocks[0].statements.split_off(5);
    cfg.blocks[0].edge = Edge::Goto(1);
    cfg.blocks.push(tail);
    assert_eq!(check_flow(cfg), first);
}

#[test]
fn a_denied_write_never_blocks_a_read_or_cancels_another_handoff() {
    let mut body = block(&[(Init(0), 1), (Init(1), 3), (Move(1), 26)], Edge::Return);
    body.statements.insert(
        2,
        super::call_block(&[0, 0, 0, 1], Edge::Return)
            .statements
            .remove(0),
    );
    let mut cfg = super::call_fixture(
        vec![body],
        &[Mode::Shared, Mode::Inout, Mode::Shared, Mode::Own],
    );
    for mutable in [true, false] {
        cfg.locals[0].mutable = mutable;
        let errors = linear_diagnostics(&cfg).unwrap();
        let [denied, moved] = &errors[..] else {
            panic!("{errors:?}")
        };
        assert_eq!(denied.span, site(14));
        if mutable {
            assert_eq!(
                (denied.code, denied.conflict),
                ("LOAN_CONFLICT", Some(site(10)))
            );
        } else {
            assert_eq!((denied.code, denied.conflict), ("LOAN_IMMUTABLE", None));
        }
        assert_eq!((moved.span, moved.prior_move), (site(26), Some(site(22))));
    }
}

#[test]
fn retaining_a_conflicting_owner_still_requires_replacement_before_reuse() {
    let mut body = block(&[(Init(0), 1), (Init(0), 26)], Edge::Return);
    body.statements.insert(
        1,
        super::call_block(&[0, 0], Edge::Return)
            .statements
            .remove(0),
    );
    let mut cfg = super::call_fixture(vec![body], &[Mode::Shared, Mode::Own]);
    assert!(matches!(linear_diagnostics(&cfg), Err(Failure::Invalid(_))));
    cfg.locals[0].mutable = true;
    cfg.blocks[0].statements[2].op = ReplaceFresh(0);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "LOAN_CONFLICT");
}

#[test]
fn assignment_uses_the_rhs_and_failed_assignment_keeps_the_old_target_origin() {
    let cfg = fixture(vec![block(
        &[
            (Init(0), 1),
            (
                ReplaceFrom {
                    source: arg(0, 4),
                    to: 1,
                },
                4,
            ),
            (
                ReplaceFrom {
                    source: arg(1, 6),
                    to: 1,
                },
                6,
            ),
            (Move(1), 8),
            (
                ReplaceFrom {
                    source: arg(0, 10),
                    to: 1,
                },
                10,
            ),
            (Move(1), 12),
        ],
        Edge::Return,
    )]);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.span, e.prior_move))
            .collect::<Vec<_>>(),
        [
            (arg(0, 10).span, Some(arg(0, 4).span)),
            (site(12), Some(site(8))),
        ]
    );
}

#[test]
fn reopening_storage_forgets_the_move_and_a_bad_tail_discards_all_reports() {
    let mut cfg = fixture(vec![block(
        &[
            (StorageLive(0), 1),
            (Init(0), 3),
            (Transfer { from: 0, to: 1 }, 5),
            (Move(0), 7),
            (StorageDead(0), 9),
            (StorageLive(0), 11),
            (Move(0), 13),
            (StorageDead(0), 15),
        ],
        Edge::Return,
    )]);
    cfg.locals[0].scoped = true;
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors.iter().map(|e| e.prior_move).collect::<Vec<_>>(),
        [Some(site(5)), None]
    );
    cfg.blocks[0].statements.pop();
    assert!(matches!(linear_diagnostics(&cfg), Err(Failure::Invalid(_))));
    cfg.blocks[0].edge = Edge::Goto(0);
    assert!(matches!(
        linear_diagnostics(&cfg),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn a_failed_transfer_never_refills_the_empty_destination() {
    let cfg = fixture(vec![block(
        &[
            (Init(1), 2),
            (Move(1), 4),
            (Transfer { from: 0, to: 1 }, 6),
            (Move(1), 8),
        ],
        Edge::Return,
    )]);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.local, e.prior_move))
            .collect::<Vec<_>>(),
        [(0, None), (1, Some(site(4)))]
    );
}

#[test]
fn an_earlier_argument_can_explain_a_later_failure_in_the_same_call() {
    let mut cfg = fixture(vec![block(
        &[
            (Init(0), 2),
            (
                CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![arg(0, 6), arg(0, 7)],
                },
                6,
            ),
        ],
        Edge::Return,
    )]);
    cfg.callees.push(
        [Mode::Own, Mode::Shared]
            .map(|mode| Parameter { ty: 0, mode })
            .into(),
    );
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        (errors[0].statement, errors[0].span, errors[0].prior_move),
        (1, arg(0, 7).span, Some(arg(0, 6).span))
    );
    assert_eq!(unique_prior_move(&cfg), Ok(errors[0].prior_move));
    cfg.callees[0][0].mode = Mode::Shared;
    assert!(linear_diagnostics(&cfg).unwrap().is_empty());
}

#[test]
fn evaluation_order_keeps_both_arguments_even_when_source_offsets_run_backwards() {
    let mut cfg = fixture(vec![block(
        &[
            (Move(1), 30),
            (
                CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![arg(0, 6), arg(0, 7)],
                },
                6,
            ),
        ],
        Edge::Return,
    )]);
    cfg.callees.push(vec![
        Parameter {
            ty: 0,
            mode: Mode::Shared
        };
        2
    ]);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.statement, e.span))
            .collect::<Vec<_>>(),
        [(0, site(30)), (1, arg(0, 6).span), (1, arg(0, 7).span)]
    );
    assert_eq!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: arg(0, 6).span,
            conflict: None,
        })
    );
}

#[test]
fn only_a_successful_own_binding_explains_the_empty_actual() {
    let mut cfg = fixture(vec![block(
        &[
            (Init(1), 2),
            (StorageLive(0), 4),
            (BindOwn { from: 1, to: 0 }, 6),
            (Move(0), 8),
            (StorageDead(0), 10),
            (StorageLive(0), 12),
            (BindOwn { from: 1, to: 0 }, 14),
            // 失败恢复仍允许检查被调体，形参可用，调用者的旧来源保持不变。
            (Move(0), 16),
            (StorageDead(0), 18),
            (Move(1), 20),
        ],
        Edge::Return,
    )]);
    cfg.locals[0].scoped = true;
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.statement, e.code, e.local, e.span, e.prior_move))
            .collect::<Vec<_>>(),
        [
            (6, "MOVE_UNAVAILABLE", 1, site(14), Some(site(6))),
            (9, "MOVE_UNAVAILABLE", 1, site(20), Some(site(6))),
        ]
    );
    // 两处拒绝分别保留来源，整图没有唯一失败。
    assert_eq!(unique_prior_move(&cfg), Ok(None));

    cfg.blocks[0].statements.remove(0);
    let errors = linear_diagnostics(&cfg).unwrap();
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.span, e.prior_move))
            .collect::<Vec<_>>(),
        [(site(6), None), (site(14), None), (site(20), None)]
    );
}

#[test]
fn a_moved_immutable_root_fails_before_an_exclusive_loan_can_begin() {
    let mut body = super::call_block(&[0, 0], Edge::Return);
    body.statements.insert(
        0,
        super::Statement {
            op: Init(0),
            span: site(1),
        },
    );
    let mut cfg = super::call_fixture(vec![body], &[Mode::Own, Mode::Inout]);
    cfg.locals[0].mutable = false;
    let errors = linear_diagnostics(&cfg).unwrap();
    let [error] = &errors[..] else {
        panic!("{errors:?}")
    };
    assert_eq!(
        (error.code, error.span, error.prior_move),
        ("LOAN_UNAVAILABLE", site(14), Some(site(10)))
    );
    // 图首错仍按原合同优先检查独占许可。
    assert_eq!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "LOAN_IMMUTABLE",
            local: 0,
            span: site(14),
            conflict: None,
        })
    );
}

/// 被拒的交付保留原值，所以之后对同一槽的 `Init` 违反存储合同：
/// 逐条查询整体返回 `Invalid`，图查询仍在首个冲突处 `Reject`。
#[test]
fn reinitializing_a_slot_that_kept_its_value_after_a_rejected_handoff_is_invalid() {
    let mut cfg = fixture(vec![block(
        &[
            (Init(0), 2),
            (
                CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![arg(0, 6), arg(0, 7)],
                },
                6,
            ),
            (Init(0), 10),
        ],
        Edge::Return,
    )]);
    cfg.callees.push(
        [Mode::Shared, Mode::Own]
            .map(|mode| Parameter { ty: 0, mode })
            .into(),
    );
    assert!(matches!(linear_diagnostics(&cfg), Err(Failure::Invalid(_))));
    assert!(matches!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            ..
        })
    ));
}
