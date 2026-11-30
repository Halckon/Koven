//! Real accepted/rejected source pairs and publication checks.

use super::*;

pub(super) const DIAGNOSTIC_SUFFIX: &str = "fun rejected(): Unit { val target = 0; target = 1 }";
pub(super) const DEFERRED_SUFFIX: &str =
    "fun rejected(): Unit { var callback: () -> Int = { 1 }; val old = replace(&callback, { 2 }) }";

fn fixture(texts: &[(&str, &str)], range: bool) -> Fixture {
    if range {
        Fixture::range_source(texts, 0)
    } else {
        Fixture::new(texts)
    }
}

pub(super) fn assert_cleared(raw: &Analysis) {
    assert!(raw.loan_action_observations.is_empty());
    assert!(raw.string_clone_loan_ends.is_empty());
    assert!(raw.formed_owned_locals.is_empty());
    assert!(raw.nullable_whens.is_empty());
    assert!(raw.borrow_return_origins.is_empty());
    assert!(raw.direct_call_loan_ends.is_empty());
    assert!(raw.borrow_call_handoffs.is_empty());
    assert!(raw.borrow_call_prefix_ends.is_empty());
    assert!(raw.borrow_results.bindings.is_empty());
    assert!(raw.borrow_results.ends.is_empty());
    assert!(raw.borrow_results.forwarded.is_empty());
    assert!(raw.borrow_results.range_returns.is_empty());
    assert!(raw.borrow_results.range_uses.is_empty());
    assert!(raw.borrow_results.call_uses.is_empty());
    assert!(raw.borrow_forward_transports.is_empty());
    assert!(raw.receiver_call_prefix_ends.is_empty());
    assert!(raw.exclusive_call_prefix_ends.is_empty());
    assert!(raw.receiver_call_return_ends.is_empty());
    assert!(raw.borrow_call_transports.is_empty());
    assert!(raw.borrow_binding_transports.is_empty());
}

pub(super) fn assert_rejections_clear(
    text: &str,
    range: bool,
    positive: impl FnOnce(&Fixture, &Analysis),
) {
    let accepted = fixture(&[("a.ko", text)], range);
    let shared = accepted.shared();
    assert!(
        shared.diagnostics().is_empty(),
        "{:?}",
        shared.diagnostics()
    );
    assert!(shared.deferred().is_empty(), "{:?}", shared.deferred());
    shared.clone().validate().unwrap();
    let raw = accepted.dataflow(&accepted.parts(&shared));
    assert!(raw.diagnostics.is_empty(), "{:?}", raw.diagnostics);
    assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
    positive(&accepted, &raw);

    for (suffix, deferred) in [(DIAGNOSTIC_SUFFIX, false), (DEFERRED_SUFFIX, true)] {
        // Keep the complete accepted source unchanged and analyze it first. In
        // particular its drop planner must produce ends before a later L0134 can
        // prevent the rejecting source's drop planner from running.
        let rejected = fixture(&[("a.ko", text), ("z.ko", suffix)], range);
        assert_eq!(
            rejected
                .names
                .names()
                .index()
                .source_units()
                .iter()
                .map(|source| source.id())
                .collect::<Vec<_>>(),
            [rejected.source(0), rejected.source(1)],
            "the real positive source is analyzed before the rejecting source"
        );
        let shared = rejected.shared();
        let raw = rejected.dataflow(&rejected.parts(&shared));
        if deferred {
            assert!(raw.diagnostics.is_empty(), "{:?}", raw.diagnostics);
            let expression = UnitExpressionId::new(
                rejected.source(1),
                rejected.expression(1, "replace(&callback, { 2 })"),
            );
            assert_eq!(
                raw.deferred,
                [UnitOwnershipDeferredFact::new(
                    expression,
                    OwnershipDeferredReason::OwnershipPrimitiveClosureTransport,
                )],
                "a real deferred-only input, not a synthetic publication replay"
            );
        } else {
            assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
            let target = rejected.expression(1, "target");
            let span = rejected.parsed[1]
                .ast()
                .expressions()
                .get(target)
                .unwrap()
                .span();
            let symbol = rejected.symbol(1, "target");
            let declaration = rejected.names.names().source_units()[symbol.source_unit().index()]
                .resolution()
                .symbols()[symbol.symbol().index()]
            .span();
            let mut expected = Diagnostic::new(
                &rejected.sources,
                Severity::Error,
                codes::catalog()
                    .unwrap()
                    .resolve(codes::IMMUTABLE_INOUT_PLACE)
                    .unwrap(),
                "assignment target is not a mutable place",
                span,
            )
            .unwrap();
            expected
                .add_label(
                    &rejected.sources,
                    declaration,
                    "immutable binding declared here",
                )
                .unwrap();
            assert_eq!(raw.diagnostics, [expected]);
            assert_eq!(rejected.sources.slice(span).unwrap(), "target");
        }
        assert!(shared.loan_action_observations().is_empty());
        assert!(shared.string_clone_loan_ends().is_empty());
        assert!(shared.receiver_call_return_ends().is_empty());
        assert!(shared.receiver_call_prefix_ends().is_empty());
        // Observe dataflow::analyze directly: CompilationUnitOwnership::new must not
        // hide a missing clear in the earlier production gate.
        assert_cleared(&raw);
        assert!(shared.direct_call_loan_ends().is_empty());
        assert!(shared.borrow_call_handoffs().is_empty());
        assert!(shared.borrow_call_transports().is_empty());
        assert!(shared.borrow_results().ends().is_empty());
        assert!(shared.borrow_call_prefix_ends().is_empty());
        assert!(shared.exclusive_call_prefix_ends().is_empty());
    }
}
