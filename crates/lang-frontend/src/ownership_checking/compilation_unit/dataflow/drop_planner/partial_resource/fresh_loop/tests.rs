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

thread_local! {
    static THREE_ROOT_CAPTURE: RefCell<Option<Vec<ThreeRootReceipt>>> =
        const { RefCell::new(None) };
    static THREE_ROOT_GUARD_CAPTURE: RefCell<Option<Vec<(UnitExpressionId, bool)>>> =
        const { RefCell::new(None) };
}

pub(super) fn observe_guard_condition(id: UnitExpressionId, supported: bool) {
    THREE_ROOT_GUARD_CAPTURE.with(|slot| {
        if let Some(rows) = slot.borrow_mut().as_mut() {
            rows.push((id, supported));
        }
    });
}

pub(super) fn observing_three() -> bool {
    THREE_ROOT_CAPTURE.with(|slot| slot.borrow().is_some())
}

pub(super) fn assert_same_round_replay_guards(
    watch: &Watch,
    checker: &Checker<'_>,
    edges: &mixed_cleanup::AuthenticatedCleanupEdges,
    unaffected: &[OwnedValue],
    body_facts: &[PlannerDropFact],
) {
    // Keep the exact authenticated planner transaction and rows; replace only
    // the supposedly unaffected live value or its generation.
    let capture = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None));
    let outside = unaffected[1].symbol;
    let mut impostor = unaffected.to_vec();
    impostor[0].symbol = outside;
    assert!(
        watch
            .same_round_peers(checker, edges, &impostor, body_facts)
            .is_none(),
        "same-type duplicate binding cannot stand in for the older birth"
    );
    let mut replaced_generation = unaffected.to_vec();
    replaced_generation[1].indexed_generation = Some(std::sync::Arc::new(()));
    assert!(
        watch
            .same_round_peers(checker, edges, &replaced_generation, body_facts)
            .is_none(),
        "same binding/span cannot stand in for another generation"
    );
    THREE_ROOT_CAPTURE.with(|slot| assert!(slot.replace(capture).is_none()));
}

pub(super) fn observe_three(receipt: ThreeRootReceipt) {
    THREE_ROOT_CAPTURE.with(|slot| {
        if let Some(rows) = slot.borrow_mut().as_mut() {
            rows.push(receipt);
        }
    });
}

#[test]
fn three_same_round_roots_seal_both_actual_exits_without_ordinary_admission() {
    const EXACT: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
    );
    assert_three_same_round_roots(EXACT, "i == 3");
}

#[test]
fn original_three_same_round_threshold_seals_both_actual_exits() {
    const ORIGINAL: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    assert_three_same_round_roots(ORIGINAL, "i >= 3");
}

#[test]
fn threshold_guard_does_not_certify_a_call_operand() {
    const ORIGINAL: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    assert_eq!(ORIGINAL.matches("i >= 3").count(), 1);
    let source = ORIGINAL.replace("i >= 3", "i >= threshold()");
    let source = format!("fun threshold(): Int = 3\n{source}");
    let fixture = Fixture::standard_source("lp01-threshold-call.ko", &source, true);
    let guard = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "i >= threshold()"));
    let inputs = fixture.inputs();
    let final_types = crate::type_checking::complete_compilation_unit_types(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        fixture.typed.types(),
    )
    .unwrap()
    .to_owned_receipt();
    THREE_ROOT_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    THREE_ROOT_GUARD_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &final_types,
    )
    .unwrap();
    let rows = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let guard_rows = THREE_ROOT_GUARD_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let observations: Vec<_> = guard_rows.iter().filter(|(id, _)| *id == guard).collect();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(!observations.is_empty() && observations.iter().all(|row| !row.1));
    assert!(rows.is_empty() && proof.is_none());
    assert!(!owned.deferred().is_empty());
}

fn assert_three_same_round_roots(text: &str, guard_text: &str) {
    let fixture = Fixture::standard_source("lp01-three-roots.ko", text, true);
    let guard = UnitExpressionId::new(fixture.source(0), fixture.expression(0, guard_text));
    let inputs = fixture.inputs();
    let final_types = crate::type_checking::complete_compilation_unit_types(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        fixture.typed.types(),
    )
    .unwrap()
    .to_owned_receipt();
    THREE_ROOT_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    THREE_ROOT_GUARD_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &final_types,
    )
    .unwrap();
    let rows = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let guard_rows = THREE_ROOT_GUARD_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let observations = guard_rows
        .iter()
        .filter(|(id, _)| *id == guard)
        .collect::<Vec<_>>();
    println!(
        "three-root guard={guard_text} actual={guard:?} observations={observations:?} receipt_count={} published={} deferred={:?}",
        rows.len(),
        proof.is_some(),
        owned.deferred()
    );
    assert!(owned.diagnostics().is_empty());
    assert!(
        !observations.is_empty() && observations.iter().all(|row| row.1),
        "actual authored guard must be admitted: {observations:?}"
    );
    let proof = proof.expect("exact same-round plan is sealed");
    assert!(proof.matches_ownership(&owned));
    let plan = proof
        .validated_plan(&fixture.typed, &final_types, &owned)
        .unwrap();
    let peers = plan.same_round_peers().expect("bounded spectator payload");
    assert!(plan.ordered_peer.is_none());
    let [
        ThreeRootReceipt {
            frame,
            births,
            caller,
            split,
            body,
            points,
            rows: [natural, explicit],
            planner_rows,
        },
    ] = rows.as_slice()
    else {
        panic!("expected one authenticated three-root observation: {rows:?}");
    };
    assert_eq!(peers.frame(), *frame);
    assert_eq!(peers.natural_drops(), natural);
    assert_eq!(peers.continue_drops(), explicit);
    for (peer, (symbol, formation, _)) in peers.births().iter().zip([births[0], births[2]]) {
        assert_eq!(peer.symbol(), symbol);
        assert_eq!(peer.formation(), formation);
        assert_eq!(
            peer.declaration(),
            fixture.names.names().source_units()[symbol.source_unit().index()]
                .resolution()
                .symbols()[symbol.symbol().index()]
            .span()
        );
    }
    let older = fixture.local(0, "older");
    let younger = fixture.local(0, "peer");
    let birth = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
    let carrier_birth = birth(r#"Guard("drop ${i}")"#);
    let mut markers = fixture.parsed[0]
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Variable {
                kind: VariableKind::Val,
                name: crate::parser::NameMarker::Present(marker),
                initializer,
                ..
            } if *initializer == carrier_birth.expression() => Some(*marker),
            _ => None,
        });
    let marker = markers
        .next()
        .expect("carrier constructor initializes a local");
    assert!(markers.next().is_none());
    let source = fixture.source(0);
    let resolution = fixture.names.names().source_units()[source.index()].resolution();
    let mut carrier_symbols = resolution
        .symbols()
        .iter()
        .filter(|symbol| symbol.span() == marker);
    let carrier = carrier_symbols
        .next()
        .expect("carrier declaration resolves");
    assert_eq!(carrier.name(), "item");
    assert!(carrier_symbols.next().is_none());
    let carrier = UnitSymbolId::new(source, carrier.id());
    assert_eq!(
        *births,
        [
            (older, birth(r#"Guard("older ${i}")"#), *frame),
            (carrier, carrier_birth, *frame),
            (younger, birth(r#"Guard("peer ${i}")"#), *frame),
        ]
    );
    use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
    assert_eq!(caller.source_unit(), source);
    assert_eq!(
        split.0,
        birth("if (take) { sink(item) } else { once({ show(item) }) }")
    );
    assert_eq!(
        split.1, 1,
        "the actual callback is in the retained else arm"
    );
    assert_eq!(body.source_unit(), source);
    assert_eq!(
        *points,
        [
            UnitDropPoint::AfterStatement(*body),
            UnitDropPoint::ControlTransfer(UnitExpressionId::new(
                source,
                fixture.expression(0, "continue"),
            )),
        ]
    );
    let declaration_origin = |root: UnitSymbolId| {
        resolution
            .symbols()
            .iter()
            .find(|symbol| symbol.id() == root.symbol())
            .expect("spectator declaration resolves")
            .span()
    };
    let expected = [
        (younger, declaration_origin(younger)),
        (older, declaration_origin(older)),
    ];
    let [natural_rows, explicit_rows] = *planner_rows;
    let points_for_pair = [natural_rows[0].point(), explicit_rows[0].point()];
    let keys = [
        mixed_cleanup::PeerRetirementKey {
            root: younger,
            formation: births[2].1,
            origin: expected[0].1,
        },
        mixed_cleanup::PeerRetirementKey {
            root: older,
            formation: births[0].1,
            origin: expected[1].1,
        },
    ];
    let authenticate =
        |rows| mixed_cleanup::CheckedPeerExitPair::authenticate(points_for_pair, rows, keys);
    assert!(authenticate([&natural_rows, &explicit_rows]).is_some());
    let extra_explicit = [explicit_rows[0], explicit_rows[1], explicit_rows[1]];
    assert!(authenticate([&natural_rows, &extra_explicit]).is_none());
    // The same symbol and declaration origin are retired on both paths.
    // A row from the natural edge cannot certify even that same peer at continue.
    let replayed_explicit = [explicit_rows[0], natural_rows[1]];
    assert!(authenticate([&natural_rows, &replayed_explicit]).is_none());
    let replayed_natural = [explicit_rows[0], natural_rows[1]];
    assert!(authenticate([&replayed_natural, &explicit_rows]).is_none());
    for ((point, rows), actual) in points
        .iter()
        .copied()
        .zip([*natural, *explicit])
        .zip(planner_rows.iter().copied())
    {
        assert_eq!(rows.each_ref().map(|row| row.point()), [point; 2]);
        assert_eq!(
            rows.each_ref().map(|row| row.target()),
            [UnitDropTarget::Named(younger), UnitDropTarget::Named(older)]
        );
        assert_eq!(
            rows.map(|row| row.value_origin()),
            expected.map(|(_, origin)| origin)
        );
        let planner_point = actual[0].point();
        assert_eq!(planner_point.into_unit(source), point);
        assert_eq!(
            mixed_cleanup::checked_peer_retirements(planner_point, &actual, expected),
            Some(actual)
        );
        assert!(
            mixed_cleanup::checked_peer_retirements(
                planner_point,
                &actual,
                [expected[1], expected[0]],
            )
            .is_none()
        );
        assert!(
            mixed_cleanup::checked_peer_retirements(
                planner_point,
                &actual,
                [(younger, marker), expected[1]],
            )
            .is_none()
        );
    }
    assert!(
        owned.validate().is_err(),
        "sealed evidence is not ordinary admission"
    );
}

#[test]
fn an_outer_owner_is_not_a_third_same_round_resource() {
    const PENDING: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    let inside = "        val older = Guard(\"older ${i}\")\n";
    let header = "    while (i < 4) {\n";
    let after = "    println(\"done\")\n";
    for fragment in [inside, header, after, "i >= 3"] {
        assert_eq!(PENDING.matches(fragment).count(), 1);
    }
    let source = PENDING
        .replace(inside, "")
        .replace(
            header,
            &format!("    val older = Guard(\"older ${{i}}\")\n{header}"),
        )
        .replace(after, &format!("    show(older)\n{after}"))
        .replace("i >= 3", "i == 3");
    let fixture = Fixture::standard_source("lp01-outer-owner.ko", &source, true);
    let older = fixture.local(0, "older");
    let formation = fixture.expression(0, r#"Guard("older ${i}")"#);
    let unit_formation = UnitExpressionId::new(fixture.source(0), formation);
    let typed = fixture.typed.types();
    let resource = typed
        .construction(unit_formation)
        .expect("the authored outer initializer constructs a resource")
        .result_type();
    assert_eq!(typed.symbol_type(older), Some(resource));
    assert_eq!(typed.is_resource_type(resource), Some(true));
    let ast = fixture.parsed[0].ast();
    let resolution = fixture.names.names().source_units()[older.source_unit().index()].resolution();
    let marker = resolution.symbols()[older.symbol().index()].span();
    let mut outer_blocks = ast.statements().iter().filter_map(|(_, block)| {
        let Statement::Block { elements } = block.payload() else {
            return None;
        };
        elements.windows(3).find_map(|triple| {
            let [first, second, third] = <[_; 3]>::try_from(triple).ok()?;
            let Statement::LocalVariable { declaration } =
                ast.statements().get(first).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                name: crate::parser::NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression { expression } = ast.statements().get(third).ok()?.payload()
            else {
                return None;
            };
            (*name == marker
                && *initializer == formation
                && matches!(
                    ast.statements().get(second).ok()?.payload(),
                    Statement::While { .. }
                )
                && *expression == fixture.expression(0, "show(older)"))
            .then_some(())
        })
    });
    assert_eq!(outer_blocks.next(), Some(()));
    assert!(outer_blocks.next().is_none());

    let inputs = fixture.inputs();
    let final_types = crate::type_checking::complete_compilation_unit_types(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        typed,
    )
    .unwrap()
    .to_owned_receipt();
    THREE_ROOT_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &final_types,
    )
    .unwrap();
    let rows = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None).unwrap());
    assert!(proof.is_none());
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(
        rows.is_empty(),
        "outer owner must not join the paired receipt: {rows:?}"
    );
}

#[test]
fn mixed_loop_outer_local_and_borrowed_formal_keep_distinct_preheader_obligations() {
    use crate::ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget};
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    const LOCAL: &str = "    val outer = Guard(\"drop outer\")\n";
    const ENTRY: &str = "fun main(): Unit { work() }";
    const SPLIT: &str = r#"if (take) { sink(item) } else { println("retain") }"#;
    for fragment in ["i < 4", "fun work(): Unit", LOCAL, ENTRY, SPLIT] {
        assert_eq!(SOURCE.matches(fragment).count(), 1);
    }
    let local = SOURCE.replace("i < 4", "i < 0");
    let borrowed = local
        .replace("fun work(): Unit", "fun work(outer: Guard): Unit")
        .replace(LOCAL, "")
        .replace(
            ENTRY,
            r#"fun main(): Unit { val outside = Guard("drop outer"); work(outside) }"#,
        );
    for rooted in [false, true] {
        for (text, owns_outer) in [(&local, true), (&borrowed, false)] {
            let fixture = Fixture::standard_source("lp01-outer-pair.ko", text, rooted);
            let inputs = fixture.inputs();
            let final_types = crate::type_checking::complete_compilation_unit_types(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                fixture.typed.types(),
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
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let qualify =
                |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            let control = qualify(SPLIT);
            assert_eq!(
                owned.deferred(),
                &[UnitOwnershipDeferredFact::new(
                    control,
                    OwnershipDeferredReason::ResourceLifetime
                )],
                "one real conditional carrier marker, rooted={rooted}, owns_outer={owns_outer}"
            );
            let proof = proof.expect("both exact loops have a mixed plan");
            let ordinary = proof.validated_plan(&fixture.typed, &final_types, &owned);
            assert_eq!(
                ordinary.is_some(),
                !owns_outer,
                "old consumer remains closed"
            );
            let plan = proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                .expect("same-transaction explicit proof");
            assert_eq!(plan.invariant_outer().is_some(), owns_outer);
            assert_eq!(
                proof
                    .for_site(
                        fixture.typed.types(),
                        &final_types,
                        plan.caller,
                        plan.generation.0,
                        plan.guard.3
                    )
                    .is_some(),
                !owns_outer
            );
            assert!(
                proof
                    .for_site_with_invariant_outer(
                        fixture.typed.types(),
                        &final_types,
                        plan.caller,
                        plan.generation.0,
                        plan.guard.3
                    )
                    .is_some()
            );
            assert_eq!(plan.split, (control, 1));
            assert_eq!(plan.transfer, MixedLoopTransfer::Continue);
            assert_eq!(plan.guard.3, qualify("continue"));
            assert_eq!(
                plan.points,
                [
                    UnitDropPoint::AfterStatement(plan.loop_scope.2),
                    UnitDropPoint::ControlTransfer(plan.guard.3)
                ]
            );
            assert_eq!(plan.generation.1, qualify(r#"Guard("drop ${i}")"#));
            assert_eq!(fixture.sources.slice(plan.generation.2), Ok("item"));
            assert_eq!(plan.generation.0.source_unit(), fixture.source(0));
            let root = &fixture.names.names().source_units()[fixture.source(0).index()]
                .resolution()
                .symbols()[plan.generation.0.symbol().index()];
            assert_eq!(root.span(), plan.generation.2);
            assert_eq!(root.name(), "item");
            assert!(plan.ordered_peer.is_none());
            assert!(plan.same_round_peers().is_none());
            assert!(plan.actions.iter().all(Vec::is_empty));
            let outside = fixture.local(0, if owns_outer { "outer" } else { "outside" });
            let outer_drops = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(outside))
                .collect::<Vec<_>>();
            let [drop] = outer_drops.as_slice() else {
                panic!("one real caller-owned lexical drop: {outer_drops:?}");
            };
            assert!(!plan.points.contains(&drop.point()));
            if let Some(outer) = plan.invariant_outer() {
                let (other, _) = crate::ownership_checking::check_with_mixed_loop_cleanup(
                    &fixture.sources,
                    &inputs,
                    &fixture.names,
                    &fixture.environment,
                    &fixture.typed,
                    &final_types,
                )
                .unwrap();
                assert!(
                    proof
                        .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &other)
                        .is_none()
                );

                assert_eq!(outer.symbol(), outside);
                assert_eq!(outer.formation(), qualify(r#"Guard("drop outer")"#));
                assert_eq!(outer.resource(), plan.generation.3);
                assert_eq!(fixture.sources.slice(outer.declaration()), Ok("outer"));
                assert_eq!(outer.post_drop(), **drop);
                assert_eq!(
                    drop.point(),
                    UnitDropPoint::AfterStatement(outer.function_body())
                );
            }
        }

        // A legal read inside the loop is outside this invariant contract.
        // It must not publish the narrow outer receipt.
        let referenced = local.replace(
            "println(\"fallthrough\")",
            "show(outer); println(\"fallthrough\")",
        );
        assert_ne!(referenced, local);
        let fixture = Fixture::standard_source("lp01-outer-reference.ko", &referenced, rooted);
        let inputs = fixture.inputs();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            fixture.typed.types(),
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
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(!owned.deferred().is_empty());
        assert!(
            proof.is_none(),
            "an outer reference cannot acquire invariant authority"
        );
    }
}

mod outer_break;
mod outer_common_borrow;

mod outer_pair;
