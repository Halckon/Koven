use super::{block, fixture};
use Edge::{Branch, Goto, Return};
use Op::{Init, Move, StorageDead, StorageLive, Transfer};
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Edge, Op, Span, TypeClass};
use koven_offline_kernel::ownership::unique_prior_move;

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
fn reachable_calls_are_unsupported_and_unreachable_structure_is_still_checked() {
    let mut cfg = fixture(vec![
        block(&[(Init(0), 1), (Move(0), 4), (Move(0), 8)], Return),
        block(
            &[(
                Op::CallUnit {
                    callee: 0,
                    arguments: vec![],
                },
                20,
            )],
            Return,
        ),
    ]);
    cfg.callees.push(vec![]);

    assert_eq!(unique_prior_move(&cfg), Ok(Some(site(4))));
    cfg.blocks[0].edge = Goto(1);
    assert!(matches!(
        unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    cfg.blocks.push(block(&[], Goto(99)));
    assert!(matches!(unique_prior_move(&cfg), Err(Failure::Invalid(_))));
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
