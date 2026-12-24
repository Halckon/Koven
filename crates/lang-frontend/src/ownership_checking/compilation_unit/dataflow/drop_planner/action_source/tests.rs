//! Actual cross-source results plus a CI-only synthetic projection guard.
use super::*;
use crate::ownership_checking::UnitLoanAction;
use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

const VIEW: &str = "fun view(source: String): borrow String from source = source";
const CALLER: &str =
    "fun run(): Unit { val owner = \"kept\"; borrow val item = view(owner); println(item) }";

#[test]
fn result_action_cross_source_preserves_caller_and_callee_lineage() {
    for sources in [
        [("a.ko", VIEW), ("b.ko", CALLER)],
        [("b.ko", CALLER), ("a.ko", VIEW)],
    ] {
        let fixture = Fixture::new(&sources);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let observation = shared
            .loan_action_observations()
            .iter()
            .find(|observation| {
                observation
                    .actions()
                    .iter()
                    .any(|action| matches!(action, UnitLoanAction::BorrowHandoffCommitted(_)))
            })
            .unwrap();
        let other = shared
            .loan_action_observations()
            .iter()
            .find(|entry| entry.source() != observation.source())
            .unwrap();
        let mut count = 0;
        for (index, action) in observation.actions().iter().enumerate() {
            match action {
                UnitLoanAction::BorrowHandoffCommitted(handoff) => {
                    assert_eq!(handoff.binding().source_unit(), observation.source());
                    assert_eq!(
                        handoff.source_loan().call().source_unit(),
                        observation.source()
                    );
                    assert_ne!(
                        handoff.source_loan().begin_span().source_id(),
                        handoff.source_loan().parameter_span().unwrap().source_id()
                    );
                }
                UnitLoanAction::BorrowBindingEnd(end) => {
                    assert_eq!(end.binding().source_unit(), observation.source());
                }
                _ => continue,
            }
            count += 1;
            let id = observation.action_id(index).unwrap();
            assert!(other.action(&id).is_none());
        }
        assert_eq!(count, 2);
    }
}

// Explicitly constructed duplicate records are CI-only. Local selections must not run this.
#[test]
fn ci_only_duplicate_binding_records_preserve_identity_and_legacy_deduplication() {
    let fixture = Fixture::new(&[("a.ko", VIEW), ("b.ko", CALLER)]);
    let shared = fixture.shared();
    let end = shared.borrow_results().ends()[0];
    for enabled in [true, false] {
        let mut source = ActionSource {
            enabled,
            ..ActionSource::default()
        };
        source.end_borrow_binding(end);
        source.end_borrow_binding(end);
        assert_eq!(source.borrow_binding_ends(), [end]);
        assert_eq!(source.len(), 0);
        assert_eq!(source.iter().count(), 0);
        let observations =
            source.finish(end.binding().source_unit(), fixture.parsed[1].source_id());
        if enabled {
            let observation = &observations[0];
            assert_eq!(observation.actions().len(), 2);
            assert_ne!(observation.action_id(0), observation.action_id(1));
        } else {
            assert!(observations.is_empty());
        }
    }
}

#[test]
fn consumer_dependency_cross_source_keeps_external_parameter_spans() {
    let fixture = Fixture::new(&[
        (
            "a.ko",
            "fun view(source: String): borrow String from source = source\nfun consume(item: String): Unit {}",
        ),
        (
            "b.ko",
            "fun run(): Unit { val owner = \"kept\"; consume(view(owner)) }",
        ),
    ]);
    let shared = fixture.shared();
    assert!(shared.clone().validate().is_ok());
    let observation = shared
        .loan_action_observations()
        .iter()
        .find(|entry| {
            entry
                .actions()
                .iter()
                .any(|action| matches!(action, UnitLoanAction::BorrowConsumerRetired(_)))
        })
        .unwrap();
    let other = shared
        .loan_action_observations()
        .iter()
        .find(|entry| entry.source() != observation.source())
        .unwrap();
    let region = observation
        .regions()
        .iter()
        .find(|region| region.protocol_version() == 4)
        .unwrap();
    assert_eq!(
        region.coverage(),
        crate::ownership_checking::UnitLoanActionCoverage::Complete
    );
    assert!(!other.owns_region(region));
    for action in observation.actions() {
        if let UnitLoanAction::BorrowConsumerRetired(retired) = action {
            let handle = retired.transfer().unwrap();
            assert!(observation.action(&handle).is_some());
            assert!(other.action(&handle).is_none());
            for (id, loan) in [
                (
                    retired.consumer_begin().unwrap(),
                    &retired.transaction().ended_loans()[0],
                ),
                (
                    retired.source_begin().unwrap(),
                    &retired.transaction().ended_loans()[1],
                ),
            ] {
                assert_eq!(
                    observation.action(&id),
                    Some(&UnitLoanAction::Begin((*loan).clone()))
                );
                assert!(other.action(&id).is_none());
            }

            for loan in retired.transaction().ended_loans() {
                assert_eq!(loan.call().source_unit(), observation.source());
                assert_eq!(loan.begin_span().source_id(), fixture.parsed[1].source_id());
                assert_ne!(
                    loan.parameter_span().unwrap().source_id(),
                    loan.begin_span().source_id()
                );
            }
        }
    }
}

/// Mechanical private marker test. Reuses an actual checked loan; these
/// deliberately altered tapes test publication rejection, not source
/// admission. The original Map projection has its independent Unit test.
#[test]
fn projected_print_marker_requires_one_exact_normal_record() {
    let fixture = Fixture::new(&[(
        "root.ko",
        r#"fun run(): Unit { val owner = "kept"; println(owner) }"#,
    )]);
    let shared = fixture.shared();
    assert!(shared.clone().validate().is_ok());
    let [loan] = shared.loans() else {
        panic!("actual original print operand");
    };
    let point = PlannerDropPoint::CallReturn(loan.call().expression());
    let actual = (point, UnitIterationCleanupAction::EndCallLoan(loan.clone()));
    let count = |source: &ActionSource| {
        source
            .iter_direct_call_ends()
            .filter(|(_, marked)| *marked)
            .count()
    };
    let original = || {
        let mut source = ActionSource::default();
        let _ = source.begin(loan.clone());
        source.push_projected_print_end(loan.clone());
        source
    };
    let source = original();
    assert_eq!(count(&source), 1);
    assert!(!source.has_no_link_carriers());
    assert_eq!(source.iter().collect::<Vec<_>>(), [&actual]);

    for duplicate_marked in [false, true] {
        let mut duplicate = original();
        if duplicate_marked {
            duplicate.push_projected_print_end(loan.clone());
        } else {
            duplicate.push(actual.clone());
        }
        assert_eq!(count(&duplicate), 0);
        assert_eq!(duplicate.iter().count(), 2);
    }

    let mut ordinary = ActionSource::default();
    ordinary.push(actual.clone());
    assert_eq!(count(&ordinary), 0);
    assert!(ordinary.has_no_link_carriers());

    let mut missing = original();
    let _ = missing.records.pop();
    assert_eq!(count(&missing), 0);
    // The original ordinal now names an actual unwind row in this test-only
    // corruption. Even the same loan cannot use the normal-return marker.
    missing.push((
        PlannerDropPoint::ControlTransfer(loan.call().expression()),
        UnitIterationCleanupAction::EndCallLoan(loan.clone()),
    ));
    assert_eq!(count(&missing), 0);
}

#[test]
fn projected_print_marker_does_not_substitute_a_different_checked_operand() {
    let fixture = Fixture::new(&[(
        "root.ko",
        r#"fun inspect(a: String, b: String): Unit {}
fun run(): Unit { val a = "left"; val b = "right"; inspect(a, b) }"#,
    )]);
    let shared = fixture.shared();
    assert!(shared.clone().validate().is_ok());
    let [first, second] = shared.loans() else {
        panic!("two real operands of one checked call");
    };
    assert_eq!(first.call(), second.call());
    assert_ne!(first.argument(), second.argument());
    let mut source = ActionSource::default();
    source.push_projected_print_end(first.clone());
    assert!(source.iter_direct_call_ends().any(|(_, marked)| marked));
    // Test-only mutation of the exact ordinal and same qualified call:
    // replacing its loan identity must not inherit the original marker.
    source.records[0] = Record::Cleanup((
        PlannerDropPoint::CallReturn(second.call().expression()),
        UnitIterationCleanupAction::EndCallLoan(second.clone()),
    ));
    assert!(!source.iter_direct_call_ends().any(|(_, marked)| marked));
}
