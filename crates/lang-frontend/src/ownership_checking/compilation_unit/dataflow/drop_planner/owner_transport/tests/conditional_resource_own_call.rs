//! Read-only witness for the exact normal Own call needed by partial-resource joins.
//! Deliberately not an execution capability or a branch-generation proof.
use super::super::super::partial_resource::observe_normal_resource_move;
use super::*;
use crate::ownership_checking::OwnershipDeferredReason;

#[test]
fn conditional_resource_producer_records_normal_own_call_without_granting_join_cleanup() {
    let source = |arms: &str, mode: &str, tail: &str| {
        format!(
            r#"class Guard() {{ deinit() {{ println("drop") }} }}
fun sink({mode} item: Guard): Unit {{ println("call") }}
fun run(flag: Boolean): Unit {{
    val original = Guard()
    val unrelated = Guard()
    {arms}
    {tail}
    return
}}"#
        )
    };
    for rooted in [false, true] {
        for (absent_arm, arms) in [
            r#"if (flag) { sink(original) } else { println("retain") }"#,
            r#"if (flag) { println("retain") } else { sink(original) }"#,
        ]
        .into_iter()
        .enumerate()
        {
            let code = source(arms, "own", r#"println("join")"#);
            let fixture = Fixture::standard_source("partial-resource.ko", &code, rooted);
            let parts = fixture.prepublication_parts();
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let qualify =
                    |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
                let call = qualify("sink(original)");
                let argument = qualify("original");
                let root = fixture.symbol(0, "original");
                let other = fixture.symbol(0, "unrelated");
                let returned = qualify("return");
                let analyzed = checker.run().expect("actual planner outcome");
                let receipt = analyzed
                    .prepared_partial_resources
                    .get(&qualify(arms))
                    .expect("exact common-exit preparation");
                assert_eq!(receipt.returned, returned);
                assert_eq!(receipt.preceding, 1);
                assert_eq!(receipt.absent_arm, absent_arm);
                assert_eq!(receipt.root, root);
                assert_eq!(receipt.argument, argument);
                assert_eq!(fixture.sources.slice(receipt.original), Ok("original"));
                let [ordinary] = receipt.ordinary.as_slice() else {
                    panic!("one actual unconditional drop emitted at the return");
                };
                assert_eq!(
                    ordinary.target(),
                    crate::ownership_checking::UnitDropTarget::Named(other)
                );
                assert_eq!(
                    ordinary.point(),
                    crate::ownership_checking::UnitDropPoint::ControlTransfer(returned)
                );
                let proof = observe_normal_resource_move(checker, call, root)
                    .expect("actual checked delivery and call normal edge");
                assert_eq!(proof.call, call);
                assert_eq!(proof.argument, argument);
                assert_eq!(proof.root, root);
                assert_ne!(root, other);
                assert!(observe_normal_resource_move(checker, call, other).is_none());
                let crate::type_checking::UnitCallableTarget::Declaration(declaration) =
                    proof.target
                else {
                    panic!("expected a free own-call declaration");
                };
                let origin = checker
                    .typed
                    .signatures()
                    .declaration(declaration)
                    .unwrap()
                    .callable()
                    .unwrap()
                    .name_span();
                assert_eq!(fixture.sources.slice(origin), Ok("sink"));
                assert!(analyzed.deferred.is_empty());
                assert_eq!(
                    analyzed
                        .drops
                        .iter()
                        .filter(|fact| fact.point() == ordinary.point())
                        .collect::<Vec<_>>(),
                    vec![ordinary],
                    "normal planner must retain the exact ordinary drop"
                );
                let product = fixture.shared();
                assert_eq!(product.deferred(), &[receipt.marker]);
                assert_eq!(receipt.marker.expression(), qualify(arms));
                assert_eq!(
                    receipt.marker.reason(),
                    OwnershipDeferredReason::ResourceLifetime
                );
                assert_eq!(
                    product.prepared_partial_resources.get(&qualify(arms)),
                    Some(receipt)
                );
                let mut without_marker = product;
                without_marker.deferred.clear();
                assert!(
                    without_marker.validate().is_err(),
                    "removing recovery marker does not grant an executable proof"
                );
            });
        }
        let arms = r#"if (flag) { sink(original) } else { println("retain") }"#;
        let unknown_tail = source(arms, "own", "sideEffect()")
            + "\nfun sideEffect(): Unit { println(\"effect\") }";
        let fixture =
            Fixture::standard_source("partial-resource-unknown-tail.ko", &unknown_tail, rooted);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let analyzed = checker.run().expect("ordinary unknown tail");
            assert!(analyzed.prepared_partial_resources.is_empty());
            assert!(analyzed.drops.is_empty());
            assert_eq!(analyzed.deferred.len(), 1);
            assert_eq!(
                analyzed.deferred[0].reason(),
                OwnershipDeferredReason::ResourceLifetime
            );
        });
        // Both joins are in the same planner source. One solved receipt must not
        // hide the unresolved caller or retain a partial set of ordinary drops.
        let mixed = source(arms, "own", r#"println("join")"#)
            + r#"
fun unresolved(flag: Boolean): Unit {
    val first = Guard()
    val second = Guard()
    if (flag) { sink(first) } else { println("stay") }
    sideEffect()
    return
}
fun sideEffect(): Unit { println("effect") }
"#;
        let fixture = Fixture::standard_source("partial-resource-mixed.ko", &mixed, rooted);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let analyzed = checker.run().expect("one unresolved caller");
            assert!(analyzed.prepared_partial_resources.is_empty());
            assert!(analyzed.drops.is_empty());
            assert_eq!(
                analyzed
                    .deferred
                    .iter()
                    .filter(|row| row.reason() == OwnershipDeferredReason::ResourceLifetime)
                    .count(),
                2,
            );
        });
        assert!(fixture.shared().validate().is_err());
        for (mode, tail, moved_read) in [
            ("", r#"println("join")"#, false),
            ("own", "sink(original)", true),
        ] {
            let code = source(arms, mode, tail);
            let fixture = Fixture::standard_source("partial-resource-negative.ko", &code, rooted);
            let parts = fixture.prepublication_parts();
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let analyzed = checker.run().expect("real rejected or borrowed Unit");
                let call = checker
                    .typed
                    .calls()
                    .iter()
                    .find(|call| {
                        let node = checker
                            .parsed
                            .ast()
                            .expressions()
                            .get(call.expression().expression())
                            .unwrap();
                        fixture.sources.slice(node.span()) == Ok("sink(original)")
                    })
                    .unwrap()
                    .expression();
                let root = fixture.symbol(0, "original");
                assert!(observe_normal_resource_move(checker, call, root).is_none());
                assert_eq!(
                    checker
                        .diagnostics
                        .iter()
                        .any(|diag| diag.code().to_string() == "L0131"),
                    moved_read,
                );
                if moved_read {
                    assert!(analyzed.drops.is_empty());
                }
            });
        }
    }
}

#[test]
fn conditional_resource_reinit_pairs_two_exact_markers_without_publishing_authority() {
    let text = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun work(take: Boolean, reinit: Boolean): Unit {
    var original = Guard("original")
    val unrelated = Guard("unrelated")
    if (take) {
        sink(original)
        if (reinit) { original = Guard("replacement") } else { println("absent") }
    } else { println("retain") }
    println("join")
    return
}
"#;
    let fixture = Fixture::standard_source("paired-resource-reinit.ko", text, false);
    let parts = fixture.prepublication_parts();
    with_fixture_checker(&fixture, &parts, false, |checker| {
        let analyzed = checker.run().expect("actual nested resource planner");
        let mut receipts = analyzed.prepared_partial_resources.values();
        let row = receipts.next().expect("one paired proof");
        assert!(receipts.next().is_none());
        let inner = row.reinit.as_ref().expect("exact assignment generation");
        assert_ne!(inner.marker.expression(), row.control);
        assert_eq!(inner.replacement_arm, 0);
        assert_eq!(row.absent_arm, 0);
        assert_eq!(row.root, fixture.symbol(0, "original"));
        assert_eq!(fixture.sources.slice(row.original), Ok("original"));
        assert_eq!(
            fixture.sources.slice(inner.replacement),
            Ok(r#"original = Guard("replacement")"#)
        );
        assert_eq!(
            inner.formation.expression(),
            fixture.expression(0, r#"Guard("replacement")"#)
        );
        assert!(analyzed.deferred.is_empty());
        let raw = fixture.shared();
        assert_eq!(raw.deferred().len(), 2);
        assert!(
            raw.deferred()
                .iter()
                .all(|marker| marker.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
        assert!(raw.validate().is_err());
    });
}

#[test]
fn fresh_loop_resource_observes_normal_body_cleanup_without_admitting_codegen() {
    const SOURCE: &str = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own arg: Guard): Unit { println("transfer") }
fun work(count: Int): Unit {
    var i = 0
    var take = true
    while (i < count) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { println("retain") }
        println("tail")
        take = !take
        i = i + 1
    }
    println("done")
}
"#;
    use crate::ownership_checking::UnitDropPoint;
    let fixture = Fixture::standard_source("fresh-loop-resource.ko", SOURCE, true);
    let parts = fixture.prepublication_parts();
    with_fixture_checker(&fixture, &parts, false, |checker| {
        let analyzed = checker.run().expect("ordinary dynamic body traversal");
        let control = checker.unit_expression(
            fixture.expression(0, r#"if (take) { sink(item) } else { println("retain") }"#),
        );
        let proof = analyzed
            .prepared_loop_resources
            .get(&control)
            .expect("exact actual normal backedge");
        assert_eq!(proof.control, control);
        assert_eq!(proof.absent_arm, 0);
        assert_eq!(proof.root, fixture.symbol(0, "item"));
        assert_eq!(fixture.sources.slice(proof.original), Ok("item"));
        assert_eq!(
            proof.call,
            checker.unit_expression(fixture.expression(0, "sink(item)"))
        );
        assert_eq!(
            proof.formed,
            checker.unit_expression(fixture.expression(0, r#"Guard("drop ${i}")"#))
        );
        assert_eq!(proof.cleanup, UnitDropPoint::AfterStatement(proof.body));
        let node = checker
            .parsed
            .ast()
            .statements()
            .get(proof.loop_statement.statement())
            .unwrap();
        assert!(
            matches!(node.payload(), crate::parser::Statement::While { condition, body, .. }
            if checker.unit_expression(*condition) == proof.condition && *body == proof.body.statement())
        );
        assert!(
            analyzed
                .deferred
                .iter()
                .any(|row| row.expression() == control
                    && row.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
    });
    let product = fixture.shared();
    assert!(
        product
            .deferred()
            .iter()
            .any(|row| row.reason() == OwnershipDeferredReason::ResourceLifetime)
    );

    let inputs = fixture.inputs();
    let callers = product
        .checked_loop_resource_callers(&fixture.typed, &inputs)
        .expect("only the separate backend loop view accepts the exact marker set");
    let [proof] = callers.values().copied().collect::<Vec<_>>()[..] else {
        panic!("one loop producer");
    };
    assert!(product.clone().validate().is_err());
    assert!(
        product
            .checked_partial_resource_callers(&fixture.typed)
            .is_none()
    );
    let mut missing = product.clone();
    missing.deferred.retain(|marker| *marker != proof.marker);
    assert!(
        missing
            .checked_loop_resource_callers(&fixture.typed, &inputs)
            .is_none()
    );
    let mut duplicate = product.clone();
    duplicate.deferred.push(proof.marker);
    assert!(
        duplicate
            .checked_loop_resource_callers(&fixture.typed, &inputs)
            .is_none()
    );
    let mut phantom = product.clone();
    phantom
        .drops
        .push(crate::ownership_checking::UnitDropFact::new(
            proof.cleanup,
            crate::ownership_checking::UnitDropTarget::Named(proof.root),
            proof.original,
        ));
    assert!(
        phantom
            .checked_loop_resource_callers(&fixture.typed, &inputs)
            .is_none()
    );

    for (before, after) in [
        (
            r#"println("tail")"#,
            r#"if (i == 1) { continue }; println("tail")"#,
        ),
        (
            r#"println("tail")"#,
            r#"if (i == 1) { break }; println("tail")"#,
        ),
        ("while (i < count)", "while (false)"),
        ("while (i < count)", "while ((false))"),
        ("while (i < count)", "while (true)"),
    ] {
        let source = SOURCE.replace(before, after);
        assert_ne!(source, SOURCE);
        let fixture = Fixture::standard_source("fresh-loop-boundary.ko", &source, true);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let analyzed = checker.run().expect("negative checked traversal");
            assert!(analyzed.prepared_loop_resources.is_empty(), "{source}");
        });
    }
}
