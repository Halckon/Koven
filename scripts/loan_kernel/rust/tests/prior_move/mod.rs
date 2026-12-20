use super::{block, fixture};
use Edge::{Branch, Goto, Return};
use Op::{Init, Move, StorageDead, StorageLive, Transfer};
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, Input, Mode, Op, Parameter, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, common_prior_move, unique_prior_move};

fn site(start: usize) -> Span {
    Span {
        start,
        end: start + 2,
    }
}

#[test]
fn distinct_failure_statements_are_not_one_diagnostic_even_with_identical_coordinates() {
    // 两臂都有同一原因，甚至错误和变量也相同，但失败语句是两个。
    let cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 5)], Branch(1, 2)),
        block(&[(Move(0), 20)], Return),
        block(&[(Move(0), 20)], Return),
    ]);
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(common_prior_move(&cfg), Ok(Some(site(5))));
}

#[test]
fn only_the_continuing_consumption_can_explain_both_next_iteration_failures() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1)], Goto(1)),
        block(&[], Branch(2, 3)),
        block(&[(Move(0), 5)], Return),
        block(&[(Move(0), 8)], Goto(1)),
    ]);
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(common_prior_move(&cfg), Ok(Some(site(8))));

    // 两臂都能回到下一轮时，即便区间相同，也有两个不同的消费站点。
    cfg.blocks[2] = block(&[(Move(0), 8)], Goto(1));
    assert_eq!(common_prior_move(&cfg), Ok(None));
}

#[test]
fn recovery_cannot_supply_an_origin_but_other_rejections_still_rule_out_a_common_cause() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 4), (Move(0), 8)], Goto(1)),
        block(&[(Init(0), 12), (Move(0), 16), (Move(0), 20)], Return),
    ]);
    assert_eq!(common_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[1] = block(&[(Init(1), 12), (Move(1), 16), (Move(1), 20)], Return);
    assert_eq!(common_prior_move(&cfg), Ok(None));

    // 即使最后一处仍是同一根的移动失败，中间的借用失败也排除共同来源。
    let cfg = call_fixture(
        vec![
            block(&[(Init(0), 1), (Move(0), 4)], Goto(1)),
            call_block(&[0], Goto(2)),
            block(&[(Move(0), 20)], Return),
        ],
        &[Mode::Shared],
    );
    assert_eq!(common_prior_move(&cfg), Ok(None));
}

#[test]
fn a_coarse_join_report_does_not_hide_the_common_origin_found_by_recovery() {
    // 合流后槽 1 只是可能有值。粗略检查误报 Move(1)，具体入口恢复证明它总可用。
    let assign = Op::ReplaceFrom {
        source: Argument {
            local: 0,
            span: site(12),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        to: 1,
    };
    let mut cfg = fixture(vec![
        block(&[], Branch(1, 2)),
        block(&[(Init(0), 1)], Goto(3)),
        block(
            &[(Init(1), 4), (Init(0), 6), (Move(0), 8), (Move(0), 24)],
            Goto(3),
        ),
        block(&[(assign, 10), (Move(1), 20)], Return),
    ]);
    cfg.blocks[3].statements[0].span = Span { start: 10, end: 16 };
    cfg.locals[0].mutable = true;
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(common_prior_move(&cfg), Ok(Some(site(8))));
}

#[test]
fn support_and_storage_validation_do_not_depend_on_the_failure_count() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 4), (Move(0), 8)], Return),
        block(&[], Return),
    ]);
    // 未知字段类型只在可达后阻止查询；两种查询给出同一 Failure。
    cfg.types.push(TypeClass::Unknown);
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
    cfg.blocks[1].statements.push(Statement {
        op: Op::CallSharedFieldOwn {
            callee: 0,
            arguments: [
                Argument {
                    local: 0,
                    span: site(10),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                Argument {
                    local: 1,
                    span: site(14),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
            ],
            field: Field {
                owner: 0,
                ty: 1,
                span: site(2),
            },
        },
        span: Span { start: 8, end: 20 },
    });
    assert_eq!(common_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[0].edge = Goto(1);
    assert!(matches!(
        unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    assert_eq!(common_prior_move(&cfg), unique_prior_move(&cfg));

    // 去掉不支持的调用，单独检查可达的存储合同错误。
    cfg.blocks[1] = block(&[], Goto(2));
    cfg.blocks
        .push(block(&[(Init(0), 20), (Init(0), 24)], Return));
    assert!(matches!(unique_prior_move(&cfg), Err(Failure::Invalid(_))));
    assert_eq!(common_prior_move(&cfg), unique_prior_move(&cfg));
}

#[test]
fn different_sites_with_the_same_span_or_an_uninitialized_arm_cannot_explain_the_join() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1)], Branch(1, 2)),
        block(&[(Move(0), 5)], Goto(3)),
        block(&[(Move(0), 5)], Goto(3)),
        block(&[(Move(0), 20)], Return),
    ]);
    assert_eq!(unique_prior_move(&cfg), Ok(None));

    cfg.blocks[0] = block(&[], Branch(1, 2));
    cfg.blocks[1] = block(&[(Init(0), 1), (Move(0), 5)], Goto(3));
    cfg.blocks[2] = block(&[], Goto(3));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(common_prior_move(&cfg), Ok(None));
}

#[test]
fn empty_loop_and_reopened_storage_cannot_supply_their_own_move_origins() {
    let empty_loop = fixture(vec![block(&[(Move(0), 10)], Goto(0))]);
    assert_eq!(unique_prior_move(&empty_loop), Ok(None));
    let mut reopened = fixture(vec![block(
        &[
            (StorageLive(0), 1),
            (Init(0), 4),
            (Move(0), 8),
            (StorageDead(0), 12),
            (StorageLive(0), 15),
            (Move(0), 20),
            (StorageDead(0), 24),
        ],
        Return,
    )]);
    reopened.locals[0].scoped = true;
    assert_eq!(unique_prior_move(&reopened), Ok(None));
}

#[test]
fn successful_refill_changes_which_move_can_be_the_cause() {
    let cfg = fixture(vec![block(
        &[
            (Init(0), 1),
            (Move(0), 4),
            (Init(1), 8),
            (Transfer { from: 1, to: 0 }, 12),
            (Move(0), 16),
            (Move(0), 20),
        ],
        Return,
    )]);
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(16))));
}

#[test]
fn a_fresh_value_after_a_join_clears_disagreement_about_the_old_value() {
    let cfg = fixture(vec![
        block(&[(Init(0), 1)], Branch(1, 2)),
        block(&[(Move(0), 4)], Goto(3)),
        block(&[(Move(0), 8)], Goto(3)),
        block(&[(Init(0), 12), (Move(0), 16), (Move(0), 20)], Return),
    ]);
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(16))));
}

#[test]
fn only_prefixes_before_the_first_failure_and_reachable_predecessors_can_supply_origins() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 4)], Goto(1)),
        block(&[(Move(0), 8), (Init(0), 12), (Move(0), 16)], Goto(1)),
        block(&[(Init(0), 24), (Move(0), 28)], Goto(1)),
    ]);
    // @16 是错误恢复后的移动，@28 在不可达的前驱内。
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[0].edge = Return;
    assert_eq!(unique_prior_move(&cfg), Ok(None));
}

#[test]
fn an_unresolved_projected_field_only_blocks_reachable_queries_after_structure_validation() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 4), (Move(0), 8)], Return),
        block(&[], Return),
    ]);
    cfg.types.push(TypeClass::Unknown);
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
    cfg.blocks[1].statements.push(Statement {
        op: Op::CallSharedFieldOwn {
            callee: 0,
            arguments: [
                Argument {
                    local: 0,
                    span: site(10),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                Argument {
                    local: 1,
                    span: site(14),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
            ],
            field: Field {
                owner: 0,
                ty: 1,
                span: site(2),
            },
        },
        span: Span { start: 8, end: 20 },
    });

    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[0].edge = Goto(1);
    assert!(matches!(
        unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    cfg.blocks.push(block(&[], Goto(99)));
    assert!(matches!(unique_prior_move(&cfg), Err(Failure::Invalid(_))));
}

fn call_block(locals: &[usize], edge: Edge) -> Block {
    let arguments = locals
        .iter()
        .enumerate()
        .map(|(index, &local)| Argument {
            local,
            span: site(10 + index * 4),
            field: None,
            element: None,
            receiver: false,
            name: None,
        })
        .collect();
    let mut block = block(&[], edge);
    block.statements.push(Statement {
        op: Op::CallUnit {
            reserved_receiver: false,
            callee: 0,
            arguments,
        },
        span: Span { start: 8, end: 24 },
    });
    block
}

fn call_fixture(blocks: Vec<Block>, modes: &[Mode]) -> Input {
    let mut cfg = fixture(blocks);
    cfg.callees.push(
        modes
            .iter()
            .map(|&mode| Parameter { ty: 0, mode })
            .collect(),
    );
    cfg
}

#[test]
fn two_own_arguments_identify_the_first_operand_but_three_report_two_failures() {
    for (locals, modes, prior) in [
        (vec![0, 0], vec![Mode::Own; 2], Some(site(10))),
        (vec![0, 0, 0], vec![Mode::Own; 3], None),
    ] {
        let cfg = call_fixture(
            vec![block(&[(Init(0), 1)], Goto(1)), call_block(&locals, Return)],
            &modes,
        );
        assert_eq!(unique_prior_move(&cfg), Ok(prior));
        assert_eq!(common_prior_move(&cfg), Ok(Some(site(10))));
    }
}

#[test]
fn a_later_borrow_in_the_same_call_can_trace_the_first_owned_operand() {
    for mode in [Mode::Shared, Mode::Inout] {
        let mut cfg = call_fixture(
            vec![block(&[(Init(1), 1)], Goto(1)), call_block(&[1, 1], Return)],
            &[Mode::Own, mode],
        );
        assert!(matches!(
            check_flow(cfg.clone()),
            Err(Failure::Reject { code: "LOAN_UNAVAILABLE", span, .. }) if span == site(14)
        ));
        assert_eq!(unique_prior_move(&cfg), Ok(Some(site(10))));

        // 先借后交是权限冲突，不能把借用当作消费点。
        cfg.callees[0].reverse();
        assert_eq!(unique_prior_move(&cfg), Ok(None));
    }
}

#[test]
fn a_failed_borrow_needs_a_unique_reaching_move_on_every_failing_path() {
    let mut cfg = call_fixture(
        vec![
            block(&[(Init(1), 1)], Branch(1, 2)),
            block(&[(Move(1), 4)], Goto(3)),
            block(&[], Goto(3)),
            call_block(&[1], Return),
        ],
        &[Mode::Inout],
    );
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(4))));
    cfg.locals[1].mutable = false;
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    cfg.callees[0][0].mode = Mode::Shared;
    cfg.blocks[2] = block(&[(Move(1), 4)], Goto(3));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    cfg.blocks[0] = block(&[], Branch(1, 2));
    cfg.blocks[1] = block(&[(Init(1), 1), (Move(1), 4)], Goto(3));
    cfg.blocks[2] = block(&[], Goto(3));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
}

#[test]
fn a_successful_call_consumes_each_owned_root_at_its_own_operand() {
    let mut cfg = call_fixture(
        vec![
            block(&[(Init(0), 1), (Init(1), 4)], Goto(1)),
            call_block(&[0, 1], Goto(2)),
            block(&[], Return),
        ],
        &[Mode::Own; 2],
    );
    assert_eq!(unique_prior_move(&cfg), Ok(None));
    assert_eq!(common_prior_move(&cfg), Ok(None));
    cfg.blocks[2] = block(&[(Move(1), 40)], Return);
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(14))));
}

#[test]
fn a_rejected_handoff_cannot_supply_a_reason_for_a_later_move() {
    let cfg = call_fixture(
        vec![
            block(&[(Init(1), 1)], Goto(1)),
            call_block(&[1, 1], Goto(2)),
            block(&[(Move(1), 40)], Return),
        ],
        &[Mode::Shared, Mode::Own],
    );
    assert!(matches!(
        check_flow(cfg.clone()),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            ..
        })
    ));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
}

#[test]
fn observing_a_root_does_not_consume_it_after_the_call_returns() {
    for mode in [Mode::Shared, Mode::Inout] {
        let mut cfg = call_fixture(
            vec![
                block(&[(Init(1), 1)], Goto(1)),
                call_block(&[1], Goto(2)),
                block(&[(Move(1), 30)], Return),
            ],
            &[mode],
        );
        assert_eq!(check_flow(cfg.clone()), Ok(()));
        cfg.blocks[2] = block(&[(Move(1), 30), (Move(1), 40)], Return);
        assert_eq!(unique_prior_move(&cfg), Ok(Some(site(30))));
    }
}

#[test]
fn equal_operand_spans_on_different_branches_are_distinct_prior_sites() {
    let cfg = call_fixture(
        vec![
            block(&[(Init(0), 1)], Branch(1, 2)),
            call_block(&[0], Goto(3)),
            call_block(&[0], Goto(3)),
            block(&[(Move(0), 40)], Return),
        ],
        &[Mode::Own],
    );
    assert_eq!(unique_prior_move(&cfg), Ok(None));
}

#[test]
fn a_loop_operand_is_a_prior_site_only_if_a_previous_iteration_consumed_the_value() {
    let mut cfg = call_fixture(
        vec![
            block(&[(Init(0), 1)], Goto(1)),
            call_block(&[0], Branch(1, 2)),
            block(&[], Return),
        ],
        &[Mode::Own],
    );
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(10))));
    cfg.blocks[0] = block(&[(Init(0), 1), (Move(0), 4)], Goto(1));
    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[0] = block(&[], Goto(1));
    assert_eq!(unique_prior_move(&cfg), Ok(None));
}

#[test]
fn invalid_storage_precedes_a_move_witness_and_invalid_structure_precedes_capabilities() {
    let mut cfg = fixture(vec![block(
        &[
            (Init(0), 1),
            (Move(0), 4),
            (Move(0), 8),
            (Init(1), 12),
            (Init(1), 16),
        ],
        Return,
    )]);
    assert!(matches!(unique_prior_move(&cfg), Err(Failure::Invalid(_))));
    cfg.types[0] = TypeClass::Copyable;
    cfg.blocks[0] = block(&[], Return);
    assert!(matches!(
        unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    cfg.blocks.push(block(&[], Goto(99)));
    assert!(matches!(unique_prior_move(&cfg), Err(Failure::Invalid(_))));
}

mod linear;
