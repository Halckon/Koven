//! Actual normal CallReturn receipts; no assumption from checked end spans.
use super::super::super::call_loan_end::imported_selector_observation;
use super::*;
use crate::{
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::Expression,
    type_checking::UnitExpressionId,
};

#[test]
fn held_loop_second_print_retires_its_actual_child_loan_only() {
    let original = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-codegen/src/ssa/refine_subset_tests/routing.rs"
    ))
    .split_once("fn ordinary_shadowed_var_reassignment_updates_outer_debug_local()")
    .unwrap()
    .1
    .split_once("let source = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0;
    let text = [
        (
            "var current = a + 1",
            "val held = \"outer\"\n    var current = a + 1",
        ),
        ("current = a + 2\n", "println(held)\n    current = a + 2\n"),
        (
            "println(label)",
            "println(label)\n            println(held)",
        ),
    ]
    .into_iter()
    .fold(original.to_owned(), |s, (a, b)| {
        assert_eq!(s.matches(a).count(), 1);
        s.replace(a, b)
    });
    assert_eq!(text.len(), 333);
    for (source, qualified) in [
        (text.clone(), true),
        (
            text.replace(
                "println(label)\n            println(held)",
                "println(held)\n            println(label)",
            ),
            true,
        ),
        (text.replace("println(label)", "println(held)"), false),
        (
            text.replace(
                "println(label)",
                "println(label)\n            println(label)",
            ),
            false,
        ),
    ] {
        let source = format!("package p\n{source}");
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("p/main.ko", &source, rooted);
            let parts = fixture.prepublication_parts();
            let unit = fixture.source(0);
            let held = fixture.local(0, "held");
            let mut calls = fixture.parsed[0]
                .ast()
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    (matches!(node.payload(), Expression::Call { .. })
                        && fixture.sources.slice(node.span()).ok() == Some("println(held)"))
                    .then_some((node.span().start(), UnitExpressionId::new(unit, id)))
                })
                .collect::<Vec<_>>();
            calls.sort_by_key(|row| row.0);
            let suffix = calls.last().expect("exact original suffix").1;
            let inner_calls = &calls[..calls.len() - 1];
            assert!(!inner_calls.is_empty());
            if qualified {
                assert_eq!(inner_calls.len(), 1);
            }
            let inside = inner_calls.last().unwrap().1;
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let (analyzed, rows) = imported_selector_observation::observe(
                    checker.parsed.source_id(),
                    inside,
                    || checker.run(),
                );
                let analyzed = analyzed.expect("actual ordinary traversal");
                assert!(checker.diagnostics.is_empty() && analyzed.deferred.is_empty());
                let [loan] = checker
                    .loans
                    .iter()
                    .filter(|loan| loan.call() == inside)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual inside loan")
                };
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert!(
                    matches!(loan.target(),UnitLoanTarget::Place(place) if place.is_root()&&place.root()==held)
                );
                let ends = analyzed
                    .direct_call_loan_ends
                    .iter()
                    .filter(|row| row.loan() == loan)
                    .collect::<Vec<_>>();
                if qualified {
                    let [raw] = rows.as_slice() else {
                        panic!("one actual cleanup row: {rows:?}")
                    };
                    let [end] = ends.as_slice() else {
                        panic!("one published child end: {ends:?}")
                    };
                    assert_eq!(&raw.loan, loan);
                    assert_eq!(raw.point, UnitDropPoint::CallReturn(inside));
                    assert!(raw.destination_selected);
                    assert_eq!((raw.preceding_drops, raw.preceding_ends), (0, 0));
                    assert_eq!(end.point(), raw.point);
                } else {
                    assert!(rows.is_empty() && ends.is_empty());
                    // A duplicate held use must not receive a receipt at either
                    // inner position, not merely at the observed later call.
                    for (_, call) in inner_calls {
                        assert!(
                            !analyzed
                                .direct_call_loan_ends
                                .iter()
                                .any(|end| end.loan().call() == *call)
                        );
                    }
                }
                let [retired] = analyzed
                    .drops
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(held))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one held owner retirement")
                };
                assert_eq!(retired.point(), UnitDropPoint::CallReturn(suffix));
                assert!(
                    analyzed
                        .direct_call_loan_ends
                        .iter()
                        .any(|row| row.loan().call() == suffix && row.point() == retired.point())
                );
            });
        }
    }
}
