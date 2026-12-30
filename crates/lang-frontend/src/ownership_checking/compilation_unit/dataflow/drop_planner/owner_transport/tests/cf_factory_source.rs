//! CF-X03: diagnostic-only source authentication of the first factory-born
//! owner on the actual ordinary complementary split. No prepared receipt is
//! published by this witness, and no construction/call identity is fabricated.
use super::super::super::{
    c1_raw_join_probe,
    partial_resource::{factory::checked_factory_source, observe_normal_resource_move},
};
use super::*;
use crate::ownership_checking::compilation_unit::prepared_partial_resource::factory::FactoryPlans;
use crate::{ownership_checking::OwnershipDeferredReason, type_checking::UnitCallableTarget};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
));
const FACTORY: &str = "fun makeFirst(): Guard = Guard(\"first\")\n";
const SPLIT: &str = "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }";

fn original_factory_pair() -> (String, String) {
    let raw = |text: &'static str| {
        text.split_once("r#\"")
            .unwrap()
            .1
            .split_once("\"#")
            .unwrap()
            .0
    };
    let original = raw(CLI.split_once("const MAIN_SOURCE: &str =").unwrap().1);
    let sink = "fun sink(own item: Guard): Unit { println(\"consume\") }\n";
    assert_eq!(original.matches(sink).count(), 1);
    let caller = original
        .replace(sink, "")
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    let anchor = "val first = Guard(\"first\")";
    assert_eq!(caller.matches(anchor).count(), 1);
    let sibling = raw(CLI
        .split_once(
            "fn project_complementary_conditional_resource_resolves_distinct_sibling_sinks()",
        )
        .unwrap()
        .1);
    assert_eq!((caller.len(), sibling.len()), (359, 128));
    let caller = caller.replacen(anchor, "val first = makeFirst()", 1);
    let sibling = format!("{sibling}{FACTORY}");
    assert_eq!((caller.len(), sibling.len()), (356, 168));
    (caller, sibling)
}

#[test]
fn cf_x03_factory_source_and_actual_unpublished_complementary_join() {
    let (caller, sibling) = original_factory_pair();
    let fixture = Fixture::new(&[("Main.ko", &caller), ("Sink.ko", &sibling)]);
    let unit = fixture.source(0);
    let sibling_unit = fixture.source(1);
    let id = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
    let call = id("makeFirst()");
    let control = id(SPLIT);
    let first = fixture.local(0, "first");
    let second = fixture.local(0, "second");
    let sentinel = fixture.local(0, "sentinel");
    let typed = fixture.typed.types();
    let resource = typed.symbol_type(first).unwrap();
    assert_eq!(typed.symbol_type(second), Some(resource));
    assert_eq!(typed.symbol_type(sentinel), Some(resource));
    let constructors = collect_construction_descriptors(typed.constructions(), 2).unwrap();
    assert!(constructors.get(&unit).unwrap().get(&call).is_none());
    let parts = fixture.prepublication_parts();

    let witness = with_fixture_checker_impl(&fixture, &parts, false, true, |checker| {
        let witness = checked_factory_source(checker, call, sibling_unit, resource, &constructors)
            .expect("exact source-qualified sibling factory");
        assert_eq!((witness.call, witness.resource), (call, resource));
        assert_eq!(
            witness.construction,
            UnitExpressionId::new(sibling_unit, fixture.expression(1, "Guard(\"first\")"))
        );
        assert_eq!(
            witness.literal,
            UnitExpressionId::new(sibling_unit, fixture.expression(1, "\"first\""))
        );
        assert!(checked_factory_source(checker, call, unit, resource, &constructors).is_none());
        assert!(
            checked_factory_source(
                checker,
                id("sinkFirst(first)"),
                sibling_unit,
                resource,
                &constructors
            )
            .is_none()
        );
        assert!(
            checked_factory_source(checker, call, sibling_unit, resource, &Default::default())
                .is_none()
        );
        let (analyzed, rows) = c1_raw_join_probe::observe(
            checker.parsed.source_id(),
            first,
            [control, control],
            || checker.run(),
        );
        let analyzed = analyzed.unwrap();
        assert!(checker.diagnostics.is_empty());
        assert!(checker.formed_owned_locals.contains(&first));
        assert!(checker.entered_calls.contains(&call));
        assert_eq!(checker.call_dispatch.get(&call), Some(&true));
        let before = rows
            .iter()
            .find(|row| row.phase == c1_raw_join_probe::Phase::BeforeMerge)
            .expect("actual split");
        assert_eq!(before.control, Some(control));
        assert_eq!(before.outcomes, Some((true, true)));
        let [None, Some(retained)] = before.owners.as_slice() else {
            panic!("factory owner transfers only on true arm: {before:?}");
        };
        assert_eq!(retained.symbol, first);
        assert!(before.drops.is_empty());
        let mut sink_targets = Vec::new();
        for (sink_call, root) in [
            (id("sinkFirst(first)"), first),
            (id("sinkSecond(second)"), second),
        ] {
            let moved =
                observe_normal_resource_move(checker, sink_call, root).expect("actual own sink");
            let UnitCallableTarget::Declaration(target) = moved.target else {
                panic!("ordinary sibling sink");
            };
            assert_eq!(
                checker.names.index().declarations()[target.index()].source_unit(),
                sibling_unit
            );
            assert_ne!(target, witness.declaration);
            sink_targets.push(target);
            assert!(observe_normal_resource_move(checker, sink_call, sentinel).is_none());
        }
        assert_eq!(sink_targets.len(), 2);
        assert_ne!(sink_targets[0], sink_targets[1]);
        let final_row = rows.last().unwrap();
        assert_eq!(final_row.phase, c1_raw_join_probe::Phase::Finished);
        assert!(
            final_row
                .deferred
                .iter()
                .any(|row| row.expression() == control
                    && row.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
        assert!(analyzed.prepared_partial_resources.is_empty());
        witness
    });

    // Read the already-completed whole Unit's actual constructor deliveries,
    // including the sibling's own source; never run the constructor here.
    let analyzed = fixture.dataflow(&parts);
    assert!(analyzed.diagnostics.is_empty());
    assert!(analyzed.prepared_partial_resources.is_empty());
    let [plan] = analyzed
        .construction_plans
        .iter()
        .filter(|plan| plan.construction() == witness.construction)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual sibling construction ownership plan");
    };
    assert!(witness.authenticates_construction_plan(plan));
    let unrelated = UnitExpressionId::new(unit, fixture.expression(0, "Guard(\"sentinel\")"));
    let [other] = analyzed
        .construction_plans
        .iter()
        .filter(|row| row.construction() == unrelated)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual different same-type constructor");
    };
    assert!(!witness.authenticates_construction_plan(other));
    println!(
        "CF-X03 actual source-qualified factory proof {witness:?}; ordinary prepared receipt remains absent"
    );
}

#[test]
fn cf_x03_factory_source_refuses_actual_block_body() {
    let (caller, sibling) = original_factory_pair();
    assert_eq!(sibling.matches(FACTORY).count(), 1);
    let sibling = sibling.replacen(
        FACTORY,
        "fun makeFirst(): Guard { return Guard(\"first\") }\n",
        1,
    );
    let fixture = Fixture::new(&[("Main.ko", &caller), ("Sink.ko", &sibling)]);
    let unit = fixture.source(0);
    let sibling_unit = fixture.source(1);
    let call = UnitExpressionId::new(unit, fixture.expression(0, "makeFirst()"));
    let root = fixture.local(0, "first");
    let typed = fixture.typed.types();
    let resource = typed.symbol_type(root).unwrap();
    let rows = collect_construction_descriptors(typed.constructions(), 2).unwrap();
    let parts = fixture.prepublication_parts();
    with_fixture_checker_impl(&fixture, &parts, false, true, |checker| {
        assert!(checked_factory_source(checker, call, sibling_unit, resource, &rows).is_none());
    });
}

// The observer enables the one private Site in this raw Checker only. It
// exercises the original production paired_columns and common-return
// receipt builder, but never offers a default/public lowering capability.
#[test]
fn cf_x03_factory_actual_private_paired_receipt() {
    let (caller, sibling) = original_factory_pair();
    let fixture = Fixture::new(&[("Main.ko", &caller), ("Sink.ko", &sibling)]);
    let unit = fixture.source(0);
    let sibling_unit = fixture.source(1);
    let id = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
    let control = id(SPLIT);
    let first = fixture.local(0, "first");
    let second = fixture.local(0, "second");
    let sentinel = fixture.local(0, "sentinel");
    let typed = fixture.typed.types();
    let resource = typed.symbol_type(first).unwrap();
    let constructors = collect_construction_descriptors(typed.constructions(), 2).unwrap();
    let parts = fixture.prepublication_parts();
    let (witness, receipt) =
        with_fixture_checker_options(&fixture, &parts, false, true, true, |checker| {
            let witness = checked_factory_source(
                checker,
                id("makeFirst()"),
                sibling_unit,
                resource,
                &constructors,
            )
            .expect("exact authenticated actual factory");

            let analyzed = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty());
            assert_eq!(analyzed.prepared_partial_resources.len(), 1);
            let proof = analyzed
                .prepared_partial_resources
                .get(&control)
                .expect("actual private paired receipt");
            assert_eq!(
                (
                    proof.root(),
                    proof.resource(),
                    proof.absent_arm(),
                    proof.call()
                ),
                (first, resource, 0, id("sinkFirst(first)"))
            );
            let column = proof
                .additional_column()
                .expect("actual second complementary column");
            assert_eq!(
                (
                    column.root(),
                    column.resource(),
                    column.call(),
                    column.consumes_on_opposite_arm()
                ),
                (second, resource, id("sinkSecond(second)"), true)
            );
            for (sink_call, recorded) in [
                (proof.call(), proof.callee()),
                (column.call(), column.callee()),
            ] {
                let crate::type_checking::UnitCallTarget::Declaration(expected) =
                    typed.call(sink_call).unwrap().target()
                else {
                    panic!("actual typed direct sibling sink");
                };
                assert_eq!(recorded, UnitCallableTarget::Declaration(expected));
                assert_eq!(
                    checker.names.index().declarations()[expected.index()].source_unit(),
                    sibling_unit
                );
                assert_ne!(expected, witness.declaration);
            }
            assert_ne!(proof.callee(), column.callee());
            let peer = proof.ordinary().expect("actual sole sentinel cleanup");
            assert_eq!(
                peer.target(),
                crate::ownership_checking::UnitDropTarget::Named(sentinel)
            );
            assert_eq!(
                peer.point(),
                crate::ownership_checking::UnitDropPoint::ControlTransfer(proof.returned())
            );
            assert!(!peer.is_conditional_temporary());
            assert!(analyzed.drops.contains(&peer));
            let pending = proof
                .pending_factory
                .expect("exact private factory identity");
            assert_eq!((pending.source, pending.root), (witness, first));
            assert!(
                proof.has_unconsumed_factory(),
                "unconsumed private receipt must not publish"
            );
            println!("CF-X03 private actual pair proof={proof:?}");
            (witness, proof.clone())
        });
    // No opt-in Checker state is installed on the real whole-Unit path.
    // The ordinary factory combination must still refuse until the sealed
    // factory-proof handoff and its consumer are connected together.
    let ordinary = fixture.dataflow(&parts);
    assert!(ordinary.prepared_partial_resources.is_empty());
    assert!(
        ordinary
            .deferred
            .iter()
            .any(|row| row.expression() == control
                && row.reason() == OwnershipDeferredReason::ResourceLifetime)
    );
    let [plan] = ordinary
        .construction_plans
        .iter()
        .filter(|row| row.construction() == witness.construction)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual sibling constructor after full Unit traversal");
    };
    assert!(witness.authenticates_construction_plan(plan));

    // Complete only against the unique actual whole-Unit plan. Missing or
    // duplicate entries and a mismatched receipt binding/source fail closed.
    let plans = FactoryPlans::new(&ordinary.construction_plans);
    assert_eq!(
        receipt.checked_pending_factory(typed, &plans),
        Some(witness)
    );
    let missing = FactoryPlans::new(
        ordinary
            .construction_plans
            .iter()
            .filter(|row| row.construction() != witness.construction),
    );
    assert!(receipt.checked_pending_factory(typed, &missing).is_none());
    let duplicated = FactoryPlans::new(ordinary.construction_plans.iter().chain([plan]));
    assert!(
        receipt
            .checked_pending_factory(typed, &duplicated)
            .is_none()
    );

    let mut wrong_root = receipt.clone();
    wrong_root.pending_factory.as_mut().unwrap().root = sentinel;
    assert!(wrong_root.checked_pending_factory(typed, &plans).is_none());
    let mut wrong_source = receipt.clone();
    wrong_source.pending_factory.as_mut().unwrap().source.call = id("sinkFirst(first)");
    assert!(
        wrong_source
            .checked_pending_factory(typed, &plans)
            .is_none()
    );
    // Completed source proof alone still grants no ordinary lowering authority.
    assert!(receipt.has_unconsumed_factory());

    // Independent admission mutation: preserve the actual published Unit
    // and its actual deferred markers, inject the complete private receipt
    // only after normal publication, and exercise the nonempty checker.
    let normal = fixture.shared();
    assert!(normal.prepared_partial_resources.is_empty());
    let mut forged = normal.clone();
    assert!(
        forged
            .prepared_partial_resources
            .insert(control, receipt.clone())
            .is_none()
    );
    assert_eq!(forged.prepared_partial_resources.len(), 1);
    assert_eq!(
        forged.prepared_partial_resources.get(&control),
        Some(&receipt)
    );
    assert_eq!(forged.deferred(), normal.deferred());
    assert!(
        forged
            .deferred()
            .iter()
            .any(|row| row.expression() == control
                && row.reason() == OwnershipDeferredReason::ResourceLifetime)
    );
    assert!(
        forged
            .checked_partial_resource_callers(&fixture.typed)
            .is_none()
    );

    // Mutation control: present the actual completed private receipt to
    // normal product publication without clearing any real deferred markers.
    // This is forbidden even if the private source/plan check succeeded.
    let mut publication_input = ordinary;
    assert!(
        publication_input
            .prepared_partial_resources
            .insert(control, receipt)
            .is_none()
    );
    let published = fixture.publish(parts, publication_input);
    assert!(published.prepared_partial_resources.is_empty());
    assert!(
        published
            .deferred()
            .iter()
            .any(|row| row.expression() == control
                && row.reason() == OwnershipDeferredReason::ResourceLifetime)
    );
    assert!(
        published
            .checked_partial_resource_callers(&fixture.typed)
            .is_none()
    );
    assert!(published.validate().is_err());
}

// A legal adjacent source with a second ordinary sibling factory is not the
// approved one-factory shape. Exercise the actual opt-in planner, not merely
// the individual source helper, and keep the ordinary default refusal.
#[test]
fn cf_x03_factory_private_pair_refuses_actual_second_factory() {
    let (caller, sibling) = original_factory_pair();
    let anchor = "val second = Guard(\"second\")";
    assert_eq!(caller.matches(anchor).count(), 1);
    let caller = caller.replacen(anchor, "val second = makeSecond()", 1);
    let sibling = format!("{sibling}fun makeSecond(): Guard = Guard(\"second\")\n");
    let fixture = Fixture::new(&[("Main.ko", &caller), ("Sink.ko", &sibling)]);
    let unit = fixture.source(0);
    let sibling_unit = fixture.source(1);
    let id = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
    let control = id(SPLIT);
    let first = fixture.local(0, "first");
    let second = fixture.local(0, "second");
    let typed = fixture.typed.types();
    let resource = typed.symbol_type(first).unwrap();
    assert_eq!(typed.symbol_type(second), Some(resource));
    let constructors = collect_construction_descriptors(typed.constructions(), 2).unwrap();
    let parts = fixture.prepublication_parts();
    with_fixture_checker_options(&fixture, &parts, false, true, true, |checker| {
        let first_source = checked_factory_source(
            checker,
            id("makeFirst()"),
            sibling_unit,
            resource,
            &constructors,
        )
        .expect("actual first factory source");
        let second_source = checked_factory_source(
            checker,
            id("makeSecond()"),
            sibling_unit,
            resource,
            &constructors,
        )
        .expect("actual second factory source");
        assert_ne!(first_source.declaration, second_source.declaration);
        assert_ne!(first_source.construction, second_source.construction);
        let analyzed = checker.run().unwrap();
        assert!(checker.diagnostics.is_empty());
        for (root, call) in [(first, first_source.call), (second, second_source.call)] {
            assert!(checker.formed_owned_locals.contains(&root));
            assert!(checker.entered_calls.contains(&call));
            assert_eq!(checker.call_dispatch.get(&call), Some(&true));
        }
        assert!(analyzed.prepared_partial_resources.is_empty());
        assert!(
            analyzed
                .deferred
                .iter()
                .any(|row| row.expression() == control
                    && row.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
    });
    let ordinary = fixture.dataflow(&parts);
    assert!(ordinary.diagnostics.is_empty());
    assert!(ordinary.prepared_partial_resources.is_empty());
    assert!(
        ordinary
            .deferred
            .iter()
            .any(|row| row.expression() == control
                && row.reason() == OwnershipDeferredReason::ResourceLifetime)
    );
}
