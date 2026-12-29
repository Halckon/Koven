//! Actual guarded third joint proof and normal publication checks.
use super::*;

#[test]
fn third_guarded_sibling_joint_actual_planner_proof() {
    use super::super::super::super::partial_resource::triple_probe;
    let (original, first, second) = original();
    let cli = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    let literal = |name: &str| {
        let text = cli
            .split_once(&format!("const {name}: &str = \""))
            .unwrap()
            .1;
        text.split_once("\";")
            .unwrap()
            .0
            .replace("\\\"", "\"")
            .replace("\\n", "\n")
    };
    let anchor = "    val second = Guard(\"second\")\n";
    assert_eq!(original.matches(anchor).count(), 1);
    assert_eq!(original.matches(OUTER).count(), 1);
    let outer = format!("{OUTER}{}", literal("THIRD_FALSE"));
    let source = original
        .replacen(anchor, &format!("{anchor}{}", literal("THIRD_ROOT")), 1)
        .replacen(OUTER, &outer, 1);
    let third = literal("THIRD_SINK");
    let twice = third_case::duplicate_candidate(&source);
    for (name, caller, actual_outer, expected) in [
        ("original", source.clone(), outer.clone(), true),
        ("missing-registry", source.clone(), outer.clone(), false),
        ("two-claimants", twice, outer.clone(), false),
        (
            "same-sibling",
            source.replace("sinkThird(third)", "sinkFirst(third)"),
            outer.replace("sinkThird(third)", "sinkFirst(third)"),
            false,
        ),
        (
            "wrong-root",
            source.replace("sinkThird(third)", "sinkThird(first)"),
            outer.replace("sinkThird(third)", "sinkThird(first)"),
            false,
        ),
    ] {
        let fixture = Fixture::new(&[
            ("Main.ko", caller.as_str()),
            ("SinkFirst.ko", first),
            ("SinkSecond.ko", second),
            ("SinkThird.ko", third.as_str()),
        ]);
        let unit = fixture.source(0);
        let qualify = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
        let controls = [qualify(INNER), qualify(&actual_outer)];
        let parts = fixture.prepublication_parts();
        let registry = name != "missing-registry";
        with_fixture_checker_impl(&fixture, &parts, false, registry, |checker| {
            let (result, proof) =
                triple_probe::observe(checker.parsed.source_id(), controls, || checker.run());
            let analyzed = result.expect("actual same-traversal source");
            assert!(
                checker.diagnostics.is_empty(),
                "{name}: {:?}",
                checker.diagnostics
            );
            assert_eq!(proof.is_some(), expected, "{name}: exact joint proof");
            if let Some(observed) = proof {
                let handoff = observed.sealed;
                assert!(analyzed.deferred.is_empty());
                assert_eq!(analyzed.prepared_partial_resources.len(), 1);
                let receipt = analyzed
                    .prepared_partial_resources
                    .get(&controls[0])
                    .unwrap();
                let markers = receipt.markers().collect::<Vec<_>>();
                assert_eq!(
                    markers
                        .iter()
                        .map(|row| row.expression())
                        .collect::<Vec<_>>(),
                    controls
                );
                assert!(
                    receipt
                        .guarded_complementary()
                        .unwrap()
                        .third_sibling()
                        .is_some()
                );
                let indexed = checker.construction_descriptors;
                let third = receipt
                    .guarded_complementary()
                    .unwrap()
                    .third_sibling()
                    .unwrap();
                let (_, formation, _) = third.birth();
                assert!(
                    receipt.validates_with_constructions(controls[0], checker.typed, |id| indexed
                        .get(&id))
                );
                let mut wrong = indexed.clone();
                let removed = wrong.remove(&formation).unwrap();
                assert!(
                    !receipt.validates_with_constructions(controls[0], checker.typed, |id| wrong
                        .get(&id))
                );
                let first = receipt.guarded_complementary().unwrap().formations()[0];
                let wrong_descriptor = wrong.get(&first).unwrap().clone();
                assert_eq!(wrong_descriptor.result_type(), removed.result_type());
                assert!(wrong.insert(formation, wrong_descriptor).is_none());
                assert!(
                    !receipt.validates_with_constructions(controls[0], checker.typed, |id| wrong
                        .get(&id))
                );
                assert_eq!(analyzed.drops, observed.checked);
                handoff.assert_actual_handoff_controls(checker, &markers, &observed.checked);
                handoff.assert_source_boundary(&fixture, checker);
                let proof = handoff.proof().clone();
                let roots =
                    ["first", "sentinel", "second", "third"].map(|name| fixture.local(0, name));
                let markers = markers.as_slice().try_into().unwrap();
                assert!(proof.validates(checker, markers));
                assert_eq!(proof.source.roots, roots);
                assert_eq!(proof.source.controls, controls);
                assert_eq!(proof.source.returned, qualify("return"));
                assert_eq!(
                    proof.source.formations,
                    [
                        r#"Guard("first")"#,
                        r#"Guard("sentinel")"#,
                        r#"Guard("second")"#,
                        r#"Guard("third")"#
                    ]
                    .map(qualify)
                );
                assert_eq!(proof.source.output, qualify(r#"println("join")"#));
                assert_eq!(proof.source.output_arg, qualify(r#""join""#));
                assert_eq!(
                    proof.source.selectors,
                    ["enabled", "takeFirst"].map(|name| fixture.symbol(0, name))
                );
                assert_eq!(
                    proof.source.conditions,
                    ["enabled", "takeFirst"].map(qualify)
                );
                assert_eq!(
                    proof.sources,
                    [fixture.source(1), fixture.source(2), fixture.source(3)]
                );
                assert_eq!(proof.moves.map(|m| m.root), [roots[0], roots[2], roots[3]]);
                let arguments = ["first", "second", "third"].map(qualify);
                assert_eq!(proof.source.arguments, arguments);
                assert_eq!(proof.moves.map(|m| m.argument), arguments);
                let resolution = fixture.names.names().source_units()[unit.index()].resolution();
                assert_eq!(
                    proof.source.origins,
                    roots.map(|root| resolution.symbols()[root.symbol().index()].span())
                );
                assert_eq!(
                    proof.source.resource,
                    fixture.typed.types().symbol_type(roots[0]).unwrap()
                );
                assert_eq!(proof.source.callable.source_unit(), unit);
                assert_eq!(
                    proof.source.callable.item(),
                    checker
                        .names
                        .index()
                        .declarations()
                        .iter()
                        .find(|row| row.source_unit() == unit && row.name() == "work")
                        .unwrap()
                        .root()
                );
                assert_eq!(
                    proof.moves.map(|m| m.call),
                    [
                        qualify("sinkFirst(first)"),
                        qualify("sinkSecond(second)"),
                        qualify("sinkThird(third)")
                    ]
                );
                assert_eq!(proof.sentinel.target(), UnitDropTarget::Named(roots[1]));
                assert_eq!(
                    proof.sentinel.point(),
                    UnitDropPoint::ControlTransfer(proof.source.returned)
                );
                for mutation in 0..10 {
                    let mut changed = proof.clone();
                    match mutation {
                        0 => changed.source.selectors.swap(0, 1),
                        1 => changed.source.formations.swap(2, 3),
                        2 => changed.source.origins.swap(2, 3),
                        3 => changed.source.arms.swap(0, 2),
                        4 => changed.moves[2] = changed.moves[1],
                        5 => changed.sources.swap(1, 2),
                        6 => changed.cleanup.swap(0, 1),
                        7 => changed.source.output_arg = changed.source.formations[0],
                        8 => changed.source.arguments.swap(0, 2),
                        9 => changed.moves[2].argument = changed.moves[0].argument,
                        _ => unreachable!(),
                    }
                    assert!(
                        !changed.validates(checker, markers),
                        "staged proof identity {mutation}"
                    );
                }
            } else {
                assert!(analyzed.prepared_partial_resources.is_empty());
                assert!(
                    analyzed
                        .deferred
                        .iter()
                        .any(|row| row.expression() == controls[1])
                );
                assert!(analyzed.drops.is_empty());
            }
        });
        if registry {
            let owned = fixture.shared();
            let prepared = owned.checked_partial_resource_callers(&fixture.typed);
            assert_eq!(
                prepared
                    .as_ref()
                    .is_some_and(|rows| rows.values().any(|receipt| receipt
                        .guarded_complementary()
                        .is_some_and(|row| row.third_sibling().is_some()))),
                expected,
                "{name}: actual publication"
            );
        }
    }
}
