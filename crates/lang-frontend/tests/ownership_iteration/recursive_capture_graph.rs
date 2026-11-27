use super::*;

#[test]
fn recursive_loop_carried_capture_does_not_publish_a_truncated_phi() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;
    let text = "fun run(flags: List<Int>) { var f: move () -> Unit = move {}\nfor (_ in flags) { f = move { f() } }\nval used = f() }";
    with_iteration_unit_evidence(text, |sources, parsed, _, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [deferred] = owned.deferred() else {
            panic!("one actual cyclic closure");
        };
        assert_eq!(
            deferred.reason(),
            OwnershipDeferredReason::RecursiveClosureCapture
        );
        let expression = parsed
            .ast()
            .expressions()
            .get(deferred.expression().expression())
            .unwrap();
        assert_eq!(sources.slice(expression.span()), Ok("move { f() }"));
        assert_atomic_unit_deferral(owned);
    });
}

fn assert_atomic_unit_deferral(
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
) {
    assert!(owned.iterations().is_empty());
    assert!(owned.drops().is_empty());
    assert!(owned.loans().is_empty());
    assert!(owned.direct_call_loan_ends().is_empty());
    assert!(owned.clone().validate().is_err());
}

#[test]
fn recursive_owned_chain_with_shared_child_stays_atomically_deferred() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, OwnershipDeferredReason,
    };

    let text = "fun read(xs: List<Int>) {}\nfun run(xs: List<Int>, flags: List<Int>) {\nvar f: move () -> Unit = move {}\nfor (_ in flags) {\n    val g: () -> Unit = { read(xs) }\n    f = move { val old = f()\nval borrowed = g() }\n}\nval used = f() }";
    with_iteration_unit_evidence(text, |sources, parsed, _, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [deferred] = owned.deferred() else {
            panic!("one actual cyclic closure, got {:?}", owned.deferred());
        };
        assert_eq!(
            deferred.reason(),
            OwnershipDeferredReason::RecursiveClosureCapture
        );
        let expression = parsed
            .ast()
            .expressions()
            .get(deferred.expression().expression())
            .unwrap();
        assert_eq!(
            sources.slice(expression.span()),
            Ok("move { val old = f()\nval borrowed = g() }")
        );
        assert_eq!(
            owned.captures()[0].borrow_kind(),
            Some(LoanKind::Shared),
            "a mutable captured place must not be mistaken for a shared child"
        );
        let captures = owned
            .captures()
            .iter()
            .map(|capture| {
                (
                    sources.slice(capture.reference_span()).unwrap(),
                    capture.mode(),
                    capture.effect(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            captures,
            [
                (
                    "xs",
                    ClosureCaptureMode::Shared,
                    ClosureCaptureEffect::Borrow
                ),
                ("f", ClosureCaptureMode::Owned, ClosureCaptureEffect::Move),
                ("g", ClosureCaptureMode::Owned, ClosureCaptureEffect::Move),
            ]
        );
        assert_atomic_unit_deferral(owned);
    });
    let finite = text.replace("val old = f()\nval borrowed = g()", "val borrowed = g()");
    with_iteration_unit_evidence(&finite, |_, _, _, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert_eq!(owned.iterations().len(), 1);
        assert!(owned.clone().validate().is_ok());
    });
}

#[test]
fn recursive_chain_keeps_scoped_shared_source_atomically_deferred() {
    use lang_frontend::{
        diagnostic::DiagnosticDetail, ownership_checking::OwnershipDeferredReason,
    };
    let original = "fun read(xs: List<Int>) {}\nfun run(first: List<Int>, flags: List<Int>) {
var f: move () -> Unit = move {}
block {
    val xs = listOf(1)
    val borrowed: () -> Unit = { read(xs) }
    for (_ in first) { f = move { f() } }
    f = move { val old = f()\nval used = borrowed() }
}
for (_ in flags) { f = move { f() } }
val used = f() }";
    let no_cycle = original.replace("f = move { f() }", "f = move {}");
    let no_scope_capture = original.replace("val used = borrowed()", "val used = 0");
    for (text, recursive, escapes) in [
        (original, true, true),
        (no_cycle.as_str(), false, true),
        (no_scope_capture.as_str(), true, false),
    ] {
        with_iteration_unit_evidence(text, |sources, parsed, _, owned| {
            // Unit proves the source escapes its block independently of the
            // recursive transport deferral, which alone was the legacy result.
            if escapes {
                let [diagnostic] = owned.diagnostics() else {
                    panic!("one scope-escape diagnostic: {:?}", owned.diagnostics());
                };
                assert_eq!(diagnostic.code().to_string(), "L0135");
                let primary = diagnostic.primary_span();
                assert_eq!(sources.slice(primary), Ok("xs"));
                assert_eq!(
                    primary.start(),
                    text.find("read(xs) }").unwrap() + "read(".len()
                );
                let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
                    panic!("label must point to the original local binding");
                };
                assert_eq!(sources.slice(declaration.span()), Ok("xs"));
                assert_eq!(
                    declaration.span().start(),
                    text.find("val xs").unwrap() + "val ".len()
                );
            } else {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            }
            let recursions = owned
                .deferred()
                .iter()
                .map(|fact| {
                    assert_eq!(
                        fact.reason(),
                        OwnershipDeferredReason::RecursiveClosureCapture
                    );
                    let node = parsed
                        .ast()
                        .expressions()
                        .get(fact.expression().expression())
                        .unwrap();
                    assert_eq!(sources.slice(node.span()), Ok("move { f() }"));
                    node.span().start()
                })
                .collect::<Vec<_>>();
            let expected = text
                .match_indices("move { f() }")
                .map(|(start, _)| start)
                .collect::<Vec<_>>();
            assert_eq!(recursions, expected);
            assert_eq!(recursions.len(), if recursive { 2 } else { 0 });
            assert_atomic_unit_deferral(owned);
        });
    }
}

#[test]
fn closure_holding_two_recursive_loop_roots_stays_atomically_deferred() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, OwnershipDeferredReason,
    };
    let text = "fun run(first: List<Int>, second: List<Int>) {\nvar f: move () -> Unit = move {}\nfor (_ in first) { f = move { f() } }\nvar g: move () -> Unit = move {}\nfor (_ in second) { g = move { g() } }\nval outer: move () -> Unit = move { val x = f()\nval y = g() }\nval used = outer() }";
    with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let outer = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (sources.slice(node.span()) == Ok("move { val x = f()\nval y = g() }")).then_some(
                    lang_frontend::type_checking::UnitExpressionId::new(unit, id),
                )
            })
            .expect("original enclosing environment");
        let outer_captures = owned.captures_of(outer).collect::<Vec<_>>();
        assert_eq!(
            outer_captures
                .iter()
                .map(|c| sources.slice(c.reference_span()).unwrap())
                .collect::<Vec<_>>(),
            ["f", "g"]
        );
        assert!(
            outer_captures
                .iter()
                .all(|capture| capture.mode() == ClosureCaptureMode::Owned
                    && capture.effect() == ClosureCaptureEffect::Move)
        );
        assert_eq!(
            owned
                .deferred()
                .iter()
                .map(|fact| {
                    assert_eq!(
                        fact.reason(),
                        OwnershipDeferredReason::RecursiveClosureCapture
                    );
                    let node = parsed
                        .ast()
                        .expressions()
                        .get(fact.expression().expression())
                        .unwrap();
                    sources.slice(node.span()).unwrap()
                })
                .collect::<Vec<_>>(),
            ["move { f() }", "move { g() }"]
        );
        assert_atomic_unit_deferral(owned);
    });
}

#[test]
fn mutually_recursive_loop_captures_do_not_publish_a_truncated_phi() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, OwnershipDeferredReason,
    };

    let text = "fun run(flags: List<Int>) { var f: move () -> Unit = move {}\nvar g: move () -> Unit = move {}\nfor (_ in flags) { block { f = move { g() } }\ng = move { f() } }\nval used = g() }";
    with_iteration_unit_evidence(text, |sources, parsed, _, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [deferred] = owned.deferred() else {
            panic!("one carried cycle, got {:?}", owned.deferred());
        };
        assert_eq!(
            deferred.reason(),
            OwnershipDeferredReason::RecursiveClosureCapture
        );
        let lambda = parsed
            .ast()
            .expressions()
            .get(deferred.expression().expression())
            .unwrap();
        assert_eq!(sources.slice(lambda.span()), Ok("move { f() }"));
        assert_eq!(
            owned
                .captures()
                .iter()
                .map(|capture| {
                    assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
                    assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
                    sources.slice(capture.reference_span()).unwrap()
                })
                .collect::<Vec<_>>(),
            ["g", "f"]
        );
        assert_atomic_unit_deferral(owned);
    });
    let finite = text
        .replace("g = move { f() }", "g = move {}")
        .replace("val used = g()", "val used = f()");
    with_iteration_unit_evidence(&finite, |_, _, _, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert_eq!(owned.iterations().len(), 1);
        assert!(owned.clone().validate().is_ok());
    });
}

#[test]
fn same_lambda_shared_capture_paths_defer_until_instance_loan_ends() {
    use lang_frontend::ownership_checking::{ClosureCaptureMode, OwnershipDeferredReason};

    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(flags: List<Int>, next: List<Int>) {
            val xs = listOf(1)
            var first: () -> Unit = {}
            var second: () -> Unit = {}
            for (_ in flags) {
                second = first
                block { first = { read(xs) } }
            }
            var outer: move () -> Unit = move { val a = first()\nval b = second() }
            for (_ in next) {}
            val used = outer()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(
        owned
            .captures()
            .iter()
            .filter(|capture| capture.mode() == ClosureCaptureMode::Shared)
            .count(),
        1,
        "the repeated inner lambda must borrow its source"
    );
    let [deferred] = owned.deferred() else {
        panic!("two inner instances cannot share one static loan-end target");
    };
    assert_eq!(
        deferred.reason(),
        OwnershipDeferredReason::AmbiguousClosureInstanceTransport
    );
    assert_eq!(
        sources.slice(
            parsed
                .ast()
                .expressions()
                .get(deferred.expression())
                .unwrap()
                .span()
        ),
        Ok("{ read(xs) }")
    );
    assert!(owned.iterations().is_empty());
    assert!(owned.cleanup_steps().is_empty());
    assert!(owned.drops().is_empty());
    assert!(owned.loan_ends().is_empty());
}

#[test]
fn recursive_capture_discards_earlier_iteration_facts_atomically() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;
    for (provider, replacement, deferred) in [
        ("second", "f = move { f() }", true),
        ("second", "f = move {}", false),
        ("listOf<Int>()", "f = move { f() }", false),
        ("listOf(1)", "f = move { f() }", false),
        ("second", "f = move { f() }; break", false),
    ] {
        let text = format!(
            "fun run(first: List<Int>, second: List<Int>) {{ for (_ in first) {{}}\nvar f: move () -> Unit = move {{}}\nfor (_ in {provider}) {{ {replacement} }}\nval used = f() }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, _, owned| {
            assert!(
                owned.diagnostics().is_empty(),
                "{text}: {:?}",
                owned.diagnostics()
            );
            if deferred {
                let [fact] = owned.deferred() else {
                    panic!("one real recursive environment: {:?}", owned.deferred());
                };
                assert_eq!(
                    fact.reason(),
                    OwnershipDeferredReason::RecursiveClosureCapture
                );
                assert_eq!(
                    sources.slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(fact.expression().expression())
                            .unwrap()
                            .span()
                    ),
                    Ok("move { f() }")
                );
                assert_atomic_unit_deferral(owned);
            } else {
                assert!(
                    owned.deferred().is_empty(),
                    "{text}: {:?}",
                    owned.deferred()
                );
                assert!(!owned.iterations().is_empty(), "keep the earlier provider");
                if replacement == "f = move {}" {
                    assert_eq!(owned.iterations().len(), 2, "both finite providers survive");
                }
                assert!(owned.clone().validate().is_ok());
            }
        });
    }
}
