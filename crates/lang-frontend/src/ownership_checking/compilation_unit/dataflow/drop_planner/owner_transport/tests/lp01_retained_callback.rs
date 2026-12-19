//! Diagnostic-only planner tape for the frozen LP-01 current-generation/same-type pair.
use super::super::origin_probe::{Event, WhileRole};
use super::*;
use crate::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource, UnitDropPoint,
    UnitDropTarget, UnitIterationCleanupAction, UnitLoanTarget,
};

#[test]
fn lp01_observes_real_callback_cleanup_on_the_retained_edge() {
    for (text, capture_name, is_current) in [
        (
            include_str!("lp01_retained_callback/same_generation.ko"),
            "item",
            true,
        ),
        (
            include_str!("lp01_retained_callback/wrong_root.ko"),
            "outside",
            false,
        ),
    ] {
        let fixture = Fixture::new(&[("lp01.ko", text)]);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(
            !owned.deferred().is_empty(),
            "stock default gate remains closed"
        );

        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            // Initialize the ordinary checker's actual lexical/liveness facts. The trace
            // below reads one original planner run before publication can suppress it.
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
            let id = |source: &str| checker.unit_expression(fixture.expression(0, source));
            let call = id(&format!("once({{ show({capture_name}) }})"));
            let formation = id(&format!("{{ show({capture_name}) }}"));
            let formed = id(r#"Guard("drop ${i}")"#);
            assert!(checker.typed.construction(formed).is_some());

            let mut captures = checker.captures_of(formation.expression());
            let capture = captures.next().expect("the one real lambda capture");
            assert!(captures.next().is_none());
            assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
            assert_eq!(capture.effect(), ClosureCaptureEffect::Borrow);
            let UnitClosureCaptureSource::Symbol(captured_root) = capture.source() else {
                panic!(
                    "expected a source-qualified symbol, got {:?}",
                    capture.source()
                );
            };
            let resolution = fixture.names.names().source_units()
                [captured_root.source_unit().index()]
            .resolution();
            assert_eq!(
                resolution.symbols()[captured_root.symbol().index()].name(),
                capture_name
            );
            if !is_current {
                // Resolve work from its actual typed ordinary call, then require
                // the precise declared parameter symbol (not main's same-name local).
                let work_call = checker.typed.call(id("work(outside)")).unwrap();
                let crate::type_checking::UnitCallTarget::Declaration(work) = work_call.target()
                else {
                    panic!("work(outside) must select its source declaration");
                };
                let callable = checker
                    .typed
                    .signatures()
                    .declaration(work)
                    .unwrap()
                    .callable()
                    .unwrap();
                let [formal] = callable.parameters() else {
                    panic!("work must have exactly one declared formal");
                };
                assert_eq!(formal.symbol(), Some(captured_root));
                assert_eq!(formal.mode(), crate::type_checking::ParameterMode::Borrow);
            }

            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.origin_probe = Some(Vec::new());
            planner.lp01_observation =
                Some(super::super::super::lp01_observation::Probe { call, result: None });
            let observed = planner.run().unwrap();
            let events = observed.origin_probe.as_ref().expect("actual origin trace");
            let mut loop_stack = Vec::new();
            let mut bound_current = None;
            let mut ran_body = Vec::new();
            for event in events {
                match event {
                    Event::WhileTraversal {
                        control,
                        role: WhileRole::BodyEnter,
                    } => {
                        loop_stack.push(*control);
                    }
                    Event::WhileTraversal {
                        control,
                        role: WhileRole::BodyExit(_),
                    } => {
                        assert_eq!(loop_stack.pop(), Some(*control));
                    }
                    Event::Bound(root, initializer) if *initializer == formed => {
                        assert!(
                            bound_current
                                .replace((*root, *loop_stack.last().expect("body")))
                                .is_none()
                        );
                    }
                    Event::DirectBorrowEnded { loan, point }
                        if loan.call() == call && *point == UnitDropPoint::CallReturn(call) =>
                    {
                        ran_body.push(
                            *loop_stack
                                .last()
                                .expect("call returned inside the loop body"),
                        );
                    }
                    _ => {}
                }
            }
            assert!(loop_stack.is_empty());
            let (current_root, control) = bound_current.expect("real, loop-local owner birth");
            assert_eq!(captured_root == current_root, is_current);
            let cut = observed
                .lp01_observation
                .as_ref()
                .and_then(|probe| probe.result.as_ref())
                .expect("same ordinary traversal must expose this exact CallReturn");
            eprintln!("LP-01 raw cut: {cut:?}");
            assert_eq!(cut.scope.birth, formed);
            assert_eq!(cut.scope.root, current_root);
            assert_eq!(cut.capture, captured_root);
            assert!(
                cut.same_live_owner_after && cut.nothing_pending_after,
                "{cut:?}"
            );
            assert_eq!(cut.owns_capture_before, is_current, "{cut:?}");
            assert_eq!(cut.protects_capture_before, is_current, "{cut:?}");
            assert!(cut.matches_exact_raw_cut, "{cut:?}");
            assert_eq!(
                checker.typed.symbol_type(captured_root),
                checker.typed.symbol_type(current_root)
            );

            let point = UnitDropPoint::CallReturn(call);
            let rows: Vec<_> = observed
                .iteration_actions
                .iter()
                .filter_map(|(at, action)| {
                    (at.into_unit(checker.source_unit) == point).then_some(action)
                })
                .collect();
            eprintln!(
                "LP-01 current={is_current} call={call:?} formation={formation:?} birth={formed:?} current_root={current_root:?} capture={captured_root:?} CallReturn={rows:#?}"
            );
            // Check each identity and their relative order; unknown extra rows remain
            // visible in the diagnostic and must be audited before any production seal.
            assert_eq!(
                ran_body,
                [control],
                "actual ordinary call end must occur at this body"
            );
            let matching = |predicate: &dyn Fn(&UnitIterationCleanupAction) -> bool| {
                let hits: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| predicate(row).then_some(index))
                    .collect();
                assert_eq!(hits.len(), 1, "exactly one row: {rows:#?}");
                hits[0]
            };
            let call_end = matching(&|row| {
                matches!(row,
                UnitIterationCleanupAction::EndCallLoan(loan)
                if loan.kind() == LoanKind::Shared
                    && loan.call() == call
                    && loan.argument() == formation
                    && matches!(loan.target(), UnitLoanTarget::Temporary(id) if *id == formation))
            });
            let capture_end = matching(&|row| {
                matches!(row,
                UnitIterationCleanupAction::EndCaptureLoan { closure, source }
                if *closure == formation && *source == capture.source())
            });
            let temporary_drop = matching(&|row| {
                matches!(row,
                UnitIterationCleanupAction::Drop(drop)
                if drop.point() == point && drop.target() == UnitDropTarget::Temporary(formation))
            });
            assert!(
                call_end < capture_end && capture_end < temporary_drop,
                "{rows:#?}"
            );
            assert!(
                !rows
                    .iter()
                    .any(|row| matches!(row, UnitIterationCleanupAction::Drop(drop)
                if drop.target() == UnitDropTarget::Named(current_root))),
                "{rows:#?}"
            );
        });
    }
}

#[test]
fn lp01_fe_receipt_is_root_scoped_without_granting_default_lowering() {
    for (source, same) in [
        (
            include_str!("lp01_retained_callback/same_generation.ko"),
            true,
        ),
        (include_str!("lp01_retained_callback/wrong_root.ko"), false),
    ] {
        let fixture = Fixture::new(&[("lp01.ko", source)]);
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
        let stock = fixture.shared();
        let (owned, proof) = crate::ownership_checking::prepare_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().is_empty());
        assert_eq!(owned.deferred(), stock.deferred());
        assert_eq!(owned.drops(), stock.drops());
        assert_eq!(owned.direct_call_loan_ends(), stock.direct_call_loan_ends());
        if !same {
            assert!(
                proof.is_none(),
                "wrong formal must not get any scoped receipt"
            );
            continue;
        }
        let proof = proof.expect("same-generation FE receipt");
        let scoped = proof
            .scoped_facts(&fixture.typed, &final_types, &owned)
            .unwrap();
        assert!(scoped.matches(&owned, &proof));
        assert!(!scoped.matches(&stock, &proof));
        let receipt = proof
            .validated_plan(&fixture.typed, &final_types, &owned)
            .unwrap()
            .retained_callback
            .as_ref()
            .unwrap();
        assert!(
            crate::ownership_checking::UnitLoweringFacts::drops(&scoped)
                .contains(&receipt.environment_drop)
        );
        let qual =
            |source: &str| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
        assert_eq!(receipt.call, qual("once({ show(item) })"));
        assert_eq!(receipt.formation, qual("{ show(item) }"));
        assert_eq!(receipt.birth, qual(r#"Guard("drop ${i}")"#));
        assert_eq!(
            receipt.environment_drop.point(),
            UnitDropPoint::CallReturn(receipt.call)
        );
        assert_eq!(
            receipt.environment_drop.target(),
            UnitDropTarget::Temporary(receipt.formation)
        );
        assert!(
            proof
                .scoped_facts(&fixture.typed, &final_types, &stock)
                .is_none(),
            "even same typed source from another transaction cannot borrow the receipt"
        );
    }
}

// These candidate rows are deliberately test-only. In particular, NeedsCarrier
// is not a Drop fact and cannot authorize lowering on either edge.
#[derive(Clone, Copy)]
struct TapeBirth {
    root: crate::name_resolution::UnitSymbolId,
    formation: crate::type_checking::UnitExpressionId,
    declaration: crate::source::Span,
}

#[derive(Clone, Copy)]
enum OrderedInput {
    NeedsCarrier(TapeBirth),
    Ordinary(crate::ownership_checking::UnitDropFact),
}

struct EdgeRows<'a> {
    point: UnitDropPoint,
    rows: &'a [crate::ownership_checking::UnitDropFact],
}

fn two_root_tape_inputs(
    [older, newer]: [TapeBirth; 2],
    capture: (
        crate::name_resolution::UnitSymbolId,
        crate::type_checking::UnitExpressionId,
    ),
    expected: [UnitDropPoint; 2],
    actual: [EdgeRows<'_>; 2],
) -> Option<[[OrderedInput; 2]; 2]> {
    if older.root == newer.root
        || older.formation == newer.formation
        || older.declaration.source_id() != newer.declaration.source_id()
        || older.declaration.start() >= newer.declaration.start()
        || capture != (newer.root, newer.formation)
        || !matches!(
            expected,
            [
                UnitDropPoint::AfterStatement(_),
                UnitDropPoint::ControlTransfer(_)
            ]
        )
    {
        return None;
    }
    let pair = |cut: EdgeRows<'_>, expected: UnitDropPoint| {
        let [row] = cut.rows else { return None };
        (cut.point == expected
            && row.point() == expected
            && row.target() == UnitDropTarget::Named(older.root)
            && row.value_origin() == older.declaration)
            .then_some([
                OrderedInput::NeedsCarrier(newer),
                OrderedInput::Ordinary(*row),
            ])
    };
    let [natural, jump] = actual;
    Some([pair(natural, expected[0])?, pair(jump, expected[1])?])
}

#[test]
fn lp01_two_root_input_order_uses_real_births_and_both_physical_peer_drops() {
    use crate::{
        parser::{Item, NameMarker, Statement},
        type_checking::UnitStatementId,
    };

    let source = include_str!("lp01_retained_callback/same_generation_with_peer.ko");
    let wrong = source.replace("once({ show(item) })", "once({ show(peer) })");
    for (text, captured_name, exact) in [(source, "item", true), (&wrong, "peer", false)] {
        let fixture = Fixture::new(&[("lp01.ko", text)]);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(!owned.deferred().is_empty());
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            let id = |source: &str| checker.unit_expression(fixture.expression(0, source));
            let peer_birth = id(r#"Guard("peer ${i}")"#);
            let item_birth = id(r#"Guard("drop ${i}")"#);
            let formation = id(&format!("{{ show({captured_name}) }}"));
            let jump = id("continue");
            let mut captures = checker.captures_of(formation.expression());
            let capture = captures.next().unwrap();
            let UnitClosureCaptureSource::Symbol(captured) = capture.source() else {
                panic!("expected a source-qualified capture");
            };
            assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
            assert!(captures.next().is_none());

            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.origin_probe = Some(Vec::new());
            let observed = planner.run().unwrap();
            let events = observed.origin_probe.as_ref().unwrap();
            let mut loop_stack = Vec::new();
            let mut births = Vec::new();
            for event in events {
                match event {
                    Event::WhileTraversal {
                        control,
                        role: WhileRole::BodyEnter,
                    } => loop_stack.push(*control),
                    Event::WhileTraversal {
                        control,
                        role: WhileRole::BodyExit(_),
                    } => assert_eq!(loop_stack.pop(), Some(*control)),
                    Event::Bound(root, initializer)
                        if [peer_birth, item_birth].contains(initializer) =>
                    {
                        births.push((*root, *initializer, *loop_stack.last().unwrap()));
                    }
                    _ => {}
                }
            }
            assert!(loop_stack.is_empty());
            let [
                (peer, observed_peer, loop_id),
                (item, observed_item, item_loop),
            ] = births.as_slice()
            else {
                panic!("expected both real births: {births:?}");
            };
            assert_eq!((*observed_peer, *observed_item), (peer_birth, item_birth));
            assert_eq!(loop_id, item_loop);
            assert_ne!(peer, item);
            assert_eq!(captured == *item, exact);
            if !exact {
                assert_eq!(captured, *peer);
            }

            let ast = checker.parsed.ast();
            let loop_node = ast.statements().get(loop_id.statement()).unwrap();
            let Statement::While { body, .. } = loop_node.payload() else {
                panic!("bound within a real while");
            };
            let Statement::Block { elements } = ast.statements().get(*body).unwrap().payload()
            else {
                panic!("expected a real loop block");
            };
            let bind = |position: usize, root, formation| {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(elements[position]).unwrap().payload()
                else {
                    panic!("expected lexical resource binding");
                };
                let Item::Variable {
                    name, initializer, ..
                } = ast.items().get(*declaration).unwrap().payload()
                else {
                    panic!("expected resource declaration");
                };
                assert_eq!(checker.marker_symbol(*name), Some(&root));
                assert_eq!(checker.unit_expression(*initializer), formation);
                let NameMarker::Present(declaration) = *name else {
                    panic!("expected binding name");
                };
                TapeBirth {
                    root,
                    formation,
                    declaration,
                }
            };
            let pair = [bind(0, *peer, peer_birth), bind(1, *item, item_birth)];
            let actual_edges = [
                UnitDropPoint::AfterStatement(UnitStatementId::new(checker.source_unit, *body)),
                UnitDropPoint::ControlTransfer(jump),
            ];
            let rows = actual_edges.map(|point| {
                events
                    .iter()
                    .filter_map(|event| match event {
                        Event::Dropped(drop) if drop.point() == point => Some(*drop),
                        _ => None,
                    })
                    .filter(|drop| {
                        [UnitDropTarget::Named(*peer), UnitDropTarget::Named(*item)]
                            .contains(&drop.target())
                    })
                    .collect::<Vec<_>>()
            });
            let tape = || {
                std::array::from_fn(|i| EdgeRows {
                    point: actual_edges[i],
                    rows: &rows[i],
                })
            };
            let candidate =
                two_root_tape_inputs(pair, (captured, item_birth), actual_edges, tape());
            if !exact {
                assert!(
                    candidate.is_none(),
                    "same-type wrong capture cannot become a carrier"
                );
                return;
            }
            for (schedule, point) in candidate
                .expect("same-lineage preliminary inputs")
                .into_iter()
                .zip(actual_edges)
            {
                let [
                    OrderedInput::NeedsCarrier(birth),
                    OrderedInput::Ordinary(peer_drop),
                ] = schedule
                else {
                    panic!("observed lexical age requires newer owner first");
                };
                assert_eq!((birth.root, birth.formation), (*item, item_birth));
                assert_eq!(peer_drop.point(), point);
                assert_eq!(peer_drop.target(), UnitDropTarget::Named(*peer));
            }

            let captured_item = (*item, item_birth);
            assert!(
                two_root_tape_inputs(pair, (*item, peer_birth), actual_edges, tape()).is_none()
            );
            assert!(
                two_root_tape_inputs([pair[1], pair[0]], captured_item, actual_edges, tape())
                    .is_none()
            );
            let [natural, mut explicit] = tape();
            explicit.rows = &[];
            assert!(
                two_root_tape_inputs(pair, captured_item, actual_edges, [natural, explicit])
                    .is_none()
            );
            let [natural, mut explicit] = tape();
            let duplicate = [rows[1][0]; 2];
            explicit.rows = &duplicate;
            assert!(
                two_root_tape_inputs(pair, captured_item, actual_edges, [natural, explicit])
                    .is_none()
            );
            let [natural, explicit] = tape();
            assert!(
                two_root_tape_inputs(pair, captured_item, actual_edges, [explicit, natural])
                    .is_none()
            );
        });
    }
}
