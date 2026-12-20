use super::{mixed_cleanup::PendingCleanupPair, *};
use crate::ownership_checking::compilation_unit::formed_tests::Fixture;
use std::cell::RefCell;

#[derive(Debug)]
struct Candidate {
    caller: UnitItemId,
    body: UnitStatementId,
    cleanup: PendingCleanupPair,
    pair_published_with_peer: bool,
}

thread_local! {
    static CAPTURE: RefCell<Option<Vec<Candidate>>> = const { RefCell::new(None) };
}

pub(super) fn observe(
    watch: &Watch,
    checker: &Checker<'_>,
    split: &PartialResourceEdges,
    backedge: &ValueState,
    body_facts: &[PlannerDropFact],
    deferred: &[UnitOwnershipDeferredFact],
) {
    let Some(cleanup) =
        PendingCleanupPair::seal(watch, checker, split, backedge, body_facts, deferred)
    else {
        return;
    };
    CAPTURE.with(|slot| {
        if let Some(rows) = slot.borrow_mut().as_mut() {
            let pair_published_with_peer = if let Some([_, explicit]) =
                cleanup.observed_peer_retirements()
            {
                // Each negative mutates one member of the actual replay. Keep the other
                // edge, callback, transfer and current analysis unchanged.
                let missing: Vec<_> = body_facts
                    .iter()
                    .copied()
                    .filter(|row| *row != explicit)
                    .collect();
                assert!(
                    PendingCleanupPair::seal(watch, checker, split, backedge, &missing, deferred)
                        .is_none()
                );
                let mut wrong_peer = split.clone();
                wrong_peer.unaffected[0].symbol = cleanup.split.retained.symbol;
                assert!(
                    PendingCleanupPair::seal(
                        watch,
                        checker,
                        &wrong_peer,
                        backedge,
                        body_facts,
                        deferred
                    )
                    .is_none()
                );
                let mut wrong_generation = split.clone();
                wrong_generation.unaffected[0].indexed_generation = Some(std::sync::Arc::new(()));
                assert!(
                    PendingCleanupPair::seal(
                        watch,
                        checker,
                        &wrong_generation,
                        backedge,
                        body_facts,
                        deferred
                    )
                    .is_none()
                );
                PendingCleanupPair::seal(watch, checker, split, backedge, body_facts, deferred)
                    .expect("same actual planner observations")
                    .into_plan(watch, checker)
                    .is_some_and(|(_, plan)| plan.ordered_peer.is_some())
            } else {
                false
            };
            rows.push(Candidate {
                caller: watch.callable,
                body: UnitStatementId::new(checker.source_unit, watch.body),
                cleanup,
                pair_published_with_peer,
            });
        }
    });
}

#[test]
fn mixed_completion_records_exact_authored_edges_without_admitting_them() {
    const SOURCE: &str = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("transfer") }
fun work(count: Int, skip: Boolean): Unit {
    var i = 0
    var take = true
    while (i < count) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { println("retain") }
        take = !take
        i = i + 1
        if (skip) { println("jump"); continue }
        println("fallthrough")
    }
    println("done")
}
"#;
    for (syntax, role) in [
        ("continue", TransferExit::Continue),
        ("break", TransferExit::Break),
        ("return", TransferExit::Return),
    ] {
        let authored = SOURCE.replace("continue", syntax);
        let fixture = Fixture::standard_source("mixed-loop.ko", &authored, true);
        CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
        let inputs = fixture.inputs();
        let typed = fixture.typed.types();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            typed,
        )
        .unwrap()
        .to_owned_receipt();
        let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        let rows = CAPTURE.with(|slot| slot.replace(None).unwrap());
        let [candidate] = rows.as_slice() else {
            panic!("expected exactly one authored loop: {rows:?}");
        };
        let source = fixture.source(0);
        assert_eq!(candidate.caller.source_unit(), source);
        assert_eq!(
            candidate.cleanup.natural.point,
            PlannerDropPoint::AfterStatement(candidate.body.statement()).into_unit(source)
        );
        let id = UnitExpressionId::new(source, fixture.expression(0, syntax));
        let control = fixture.parsed[0]
            .ast()
            .expressions()
            .get(candidate.cleanup.transfer_guard.control.expression())
            .unwrap();
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = control.payload()
        else {
            panic!("expected authored no-else guard");
        };
        assert_eq!(*condition, fixture.expression(0, "skip"));
        assert_eq!(
            candidate.cleanup.transfer_guard.condition,
            UnitExpressionId::new(source, *condition)
        );
        assert_eq!(
            candidate.cleanup.transfer_guard.arm,
            UnitStatementId::new(source, *then_branch)
        );
        assert_eq!(candidate.cleanup.transfer_guard.jump, id);
        let root = candidate.cleanup.split.retained.symbol;
        let proof = proof.expect("exact mixed cleanup pair");
        let plan = proof
            .for_site(typed, &final_types, candidate.caller, root, id)
            .unwrap();
        let ordinary = |edge: &super::mixed_cleanup::PendingCarrierDrop| {
            edge.ordinary
                .iter()
                .map(|action| action.into_unit(source))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            plan.actions,
            [
                ordinary(&candidate.cleanup.natural),
                ordinary(&candidate.cleanup.explicit)
            ]
        );
        assert!(
            proof
                .for_site(
                    typed,
                    &final_types,
                    candidate.caller,
                    fixture.local(0, "take"),
                    id,
                )
                .is_none()
        );
        assert!(
            proof
                .for_site(
                    typed,
                    &final_types,
                    candidate.caller,
                    root,
                    candidate.cleanup.transfer_guard.condition,
                )
                .is_none()
        );

        assert_eq!(candidate.cleanup.transfer_guard.role, role);
        assert_eq!(
            candidate.cleanup.explicit.point,
            crate::ownership_checking::UnitDropPoint::ControlTransfer(id)
        );
        for edge in [&candidate.cleanup.natural, &candidate.cleanup.explicit] {
            assert_eq!(edge.root, candidate.cleanup.split.retained.symbol);
            assert_eq!(edge.carrier_split, candidate.cleanup.split.control);
            assert_eq!(edge.retained_arm, 1 - candidate.cleanup.split.absent_arm);
            assert!(
                edge.ordinary
                    .iter()
                    .all(|action| { action.target() != PlannerDropTarget::Named(edge.root) })
            );
        }
        assert_ne!(
            candidate.cleanup.natural.point,
            candidate.cleanup.explicit.point
        );
        assert_ne!(candidate.cleanup.split.transferred.call, id);
        // Capturing a mixed-loop proof restores existing ordinary planner rows.
        // Only the conditional carrier action stays out of those rows.
        for edge in [&candidate.cleanup.natural, &candidate.cleanup.explicit] {
            let at_point = owned
                .drops()
                .iter()
                .filter(|fact| fact.point() == edge.point);
            assert!(at_point.clone().eq(ordinary(edge).iter()));
            assert!(at_point.into_iter().all(|fact| {
                fact.target() != crate::ownership_checking::UnitDropTarget::Named(edge.root)
            }));
        }
        assert!(
            !owned.drops().is_empty(),
            "ordinary drops must be preserved"
        );

        assert!(
            owned.validate().is_err(),
            "observation must not grant admission"
        );
    }
}

#[test]
fn peer_pair_seals_and_publishes_the_same_two_physical_exits() {
    use crate::ownership_checking::UnitDropPoint;

    const SOURCE: &str = include_str!(
        "../../owner_transport/tests/lp01_retained_callback/same_generation_with_peer.ko"
    );
    let wrong = SOURCE.replace("once({ show(item) })", "once({ show(peer) })");
    for (source, valid_capture) in [(SOURCE, true), (wrong.as_str(), false)] {
        let fixture = Fixture::standard_source("lp01-two-roots.ko", source, true);
        let inputs = fixture.inputs();
        let typed = fixture.typed.types();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            typed,
        )
        .unwrap()
        .to_owned_receipt();
        CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
        let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        let rows = CAPTURE.with(|slot| slot.replace(None).unwrap());
        assert!(owned.diagnostics().is_empty());
        if !valid_capture {
            assert!(
                proof.is_none(),
                "wrong root must not publish a Refine proof"
            );
            assert!(
                rows.is_empty(),
                "same-typed peer capture has no item witness"
            );
            assert!(owned.validate().is_err());
            continue;
        }
        let [candidate] = rows.as_slice() else {
            panic!("expected one same-transaction two-root seal: {rows:?}");
        };
        assert!(candidate.pair_published_with_peer);
        let root = candidate.cleanup.split.transferred.root;
        let peer = fixture.local(0, "peer");
        let jump = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "continue"));
        let [natural, explicit] = candidate.cleanup.observed_peer_retirements().unwrap();
        let proof = proof.expect("sealed pair must retain scoped authority");
        let plan = proof
            .validated_plan(&fixture.typed, &final_types, &owned)
            .unwrap();
        let peer_birth = UnitExpressionId::new(
            fixture.source(0),
            fixture.expression(0, r#"Guard("peer ${i}")"#),
        );
        assert_eq!(
            plan.ordered_peer,
            Some((
                peer,
                peer_birth,
                [natural, explicit].map(|row| row.into_unit(fixture.source(0)))
            ))
        );
        assert_eq!(candidate.cleanup.split.retained.symbol, root);
        assert_eq!(candidate.cleanup.natural.root, root);
        assert_eq!(candidate.cleanup.explicit.root, root);
        assert_eq!(
            candidate.cleanup.natural.point,
            UnitDropPoint::AfterStatement(candidate.body)
        );
        assert_eq!(
            candidate.cleanup.explicit.point,
            UnitDropPoint::ControlTransfer(jump)
        );
        for (row, edge) in [
            (natural, &candidate.cleanup.natural),
            (explicit, &candidate.cleanup.explicit),
        ] {
            assert_eq!(row.point().into_unit(fixture.source(0)), edge.point);
            assert_eq!(row.target(), PlannerDropTarget::Named(peer));
        }
        assert!(owned.validate().is_err());
    }
}
