use super::super::*;
use lang_frontend::ownership_checking::{UnitIterationCleanupAction, UnitLoanAction};

#[test]
fn completed_concat_prefix_ends_after_later_boolean_and_on_each_actual_return() {
    for prefix in [r#""outer" + " loan""#, r#"("outer" + " loan")"#] {
        let continuation = "if (outer) { while (flag) { return }; return } else { true }";
        let call = format!("consume({prefix}, {continuation})");
        let source = format!(
            "fun consume(text: String, flag: Boolean): Unit {{ println(text) }}\nfun work(outer: Boolean, flag: Boolean): Unit {{ {call} }}"
        );
        let observed = observe(&source);
        assert_units_admitted(&observed);
        for unit in &observed.units {
            let matching = unit
                .loans()
                .iter()
                .filter(|loan| observed.sources.slice(loan.end_span()).ok() == Some(call.as_str()))
                .collect::<Vec<_>>();
            let [first, later] = matching.as_slice() else {
                panic!("exact two source-qualified loans: {matching:?}");
            };
            assert_eq!(observed.sources.slice(first.begin_span()), Ok(prefix));
            assert_eq!(observed.sources.slice(later.begin_span()), Ok(continuation));
            for loan in [*first, *later] {
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
                assert_eq!(loan.call(), first.call());
                assert!(unit.call_argument_completed(loan.argument()));
            }
            assert_eq!(unit.call_may_dispatch(first.call()), Some(true));
            let drops = unit
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(first.argument()))
                .collect::<Vec<_>>();
            assert_eq!(drops.len(), 3, "two abrupt exits and one normal cleanup");
            let normal = UnitDropPoint::CallReturn(first.call());
            let mut abrupt = Vec::new();
            for drop in &drops {
                assert_eq!(drop.value_origin(), first.begin_span());
                assert!(!drop.is_conditional_temporary());
                if let UnitDropPoint::ControlTransfer(transfer) = drop.point() {
                    let node = observed
                        .parsed
                        .ast()
                        .expressions()
                        .get(transfer.expression())
                        .unwrap();
                    assert!(matches!(
                        node.payload(),
                        Expression::Return { value: None, .. }
                    ));
                    assert_eq!(observed.sources.slice(node.span()), Ok("return"));
                    abrupt.push(drop.point());
                } else {
                    assert_eq!(drop.point(), normal);
                }
            }
            assert_eq!(abrupt.len(), 2);
            assert_ne!(abrupt[0], abrupt[1]);
            let [observation] = unit.loan_action_observations() else {
                panic!("one source action observation");
            };
            let actions = observation.actions();
            let begin = |needle: &lang_frontend::ownership_checking::UnitLoanFact| {
                let matching = actions
                    .iter()
                    .enumerate()
                    .filter_map(|(index, action)| {
                        matches!(action, UnitLoanAction::Begin(actual) if actual == needle)
                            .then_some(index)
                    })
                    .collect::<Vec<_>>();
                let [index] = matching.as_slice() else {
                    panic!("one actual acquisition: {matching:?}")
                };
                *index
            };
            let first_begin = begin(first);
            let later_begin = begin(later);
            assert!(first_begin < later_begin);
            for drop in drops {
                let point = drop.point();
                let rows = actions
                    .iter()
                    .enumerate()
                    .filter_map(|(index, action)| match action {
                        UnitLoanAction::Cleanup { point: at, action } if *at == point => {
                            Some((index, action))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let ends = unit
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.point() == point)
                    .collect::<Vec<_>>();
                if point == normal {
                    let [
                        (later_at, UnitIterationCleanupAction::EndCallLoan(actual_later)),
                        (first_at, UnitIterationCleanupAction::EndCallLoan(actual_first)),
                        (drop_at, UnitIterationCleanupAction::Drop(actual_drop)),
                    ] = rows.as_slice()
                    else {
                        panic!("actual normal LIFO actions: {rows:?}")
                    };
                    assert_eq!(actual_later, *later);
                    assert_eq!(actual_first, *first);
                    assert_eq!(actual_drop, drop);
                    assert!(later_begin < *later_at && later_at < first_at && first_at < drop_at);
                    let [later_end, first_end] = ends.as_slice() else {
                        panic!("normal receipts: {ends:?}")
                    };
                    assert_eq!(later_end.loan(), *later);
                    assert_eq!(first_end.loan(), *first);
                    assert_eq!(later_end.preceding_drops(), 0);
                    assert_eq!(first_end.preceding_drops(), 0);
                    assert_eq!(later_end.preceding_call_loan_ends(), 0);
                    assert_eq!(first_end.preceding_call_loan_ends(), 1);
                } else {
                    let [
                        (first_at, UnitIterationCleanupAction::EndCallLoan(actual)),
                        (drop_at, UnitIterationCleanupAction::Drop(actual_drop)),
                    ] = rows.as_slice()
                    else {
                        panic!("actual abrupt actions: {rows:?}")
                    };
                    assert_eq!(actual, *first);
                    assert_eq!(actual_drop, drop);
                    assert!(first_begin < *first_at && first_at < drop_at);
                    let [end] = ends.as_slice() else {
                        panic!("abrupt receipts: {ends:?}")
                    };
                    assert_eq!(end.loan(), *first);
                    assert_eq!(end.preceding_drops(), 0);
                    assert_eq!(end.preceding_call_loan_ends(), 0);
                }
            }
            assert_eq!(
                unit.direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.loan() == *first)
                    .count(),
                3
            );
            assert_eq!(
                unit.direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.loan() == *later)
                    .count(),
                1
            );
        }
    }
}

#[test]
fn concat_prefix_receipts_do_not_authorize_named_or_effectful_inputs() {
    for (prefix, named) in [
        (r#""outer" + " loan""#, true),
        (r#"make() + " loan""#, false),
    ] {
        let continuation = "if (outer) { while (flag) { return }; return } else { true }";
        let call = if named {
            format!("consume(text = {prefix}, flag = {continuation})")
        } else {
            format!("consume({prefix}, {continuation})")
        };
        let source = format!(
            "fun make(): String = \"outer\"\nfun consume(text: String, flag: Boolean): Unit {{ println(text) }}\nfun work(outer: Boolean, flag: Boolean): Unit {{ {call} }}"
        );
        let observed = observe(&source);
        assert_units_admitted(&observed);
        for unit in &observed.units {
            let matching = unit
                .loans()
                .iter()
                .filter(|loan| {
                    observed.sources.slice(loan.end_span()).ok() == Some(call.as_str())
                        && observed.sources.slice(loan.begin_span()).ok() == Some(prefix)
                })
                .collect::<Vec<_>>();
            let [loan] = matching.as_slice() else {
                panic!("actual concat prefix: {matching:?}")
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            assert_eq!(
                unit.drops()
                    .iter()
                    .filter(|drop| drop.target() == UnitDropTarget::Temporary(loan.argument()))
                    .count(),
                3
            );
            // The ordinary action is not manufactured just because typed
            // descriptors and drop facts match. The unsupported operand stays closed.
            assert!(
                !unit
                    .direct_call_loan_ends()
                    .iter()
                    .any(|end| end.loan() == *loan)
            );
        }
    }
}
