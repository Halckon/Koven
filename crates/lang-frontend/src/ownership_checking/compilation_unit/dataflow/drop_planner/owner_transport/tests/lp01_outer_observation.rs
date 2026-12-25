//! Observe real uncommitted planner rows; the ordinary route stays refused.
use super::super::super::PlannerDropTarget;
use super::*;

#[test]
fn lp01_outer_local_observes_both_edges_and_original_lexical_drop() {
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-raw.ko", SOURCE, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().is_empty(), "ordinary route stays closed");
        let outer = fixture.local(0, "outer");
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty());
            let formed = fixture.expression(0, r#"Guard("drop ${i}")"#);
            let mut locals = checker.parsed.ast().items().iter().filter_map(|(_, row)| {
                let crate::parser::Item::Variable {
                    name, initializer, ..
                } = row.payload()
                else {
                    return None;
                };
                if *initializer == formed {
                    checker.marker_symbol(*name).copied()
                } else {
                    None
                }
            });
            let carrier = locals.next().expect("typed carrier local");
            assert!(locals.next().is_none());
            use super::super::super::partial_resource::fresh_loop::outer_observation::Probe;
            assert!(Probe::checked(checker, carrier, None, outer).is_none());
            let probe = Probe::checked(checker, outer, None, carrier)
                .expect("typed lexical outer and carrier");
            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.partial_resource.outer_probe = Some(Box::new(probe));
            let planner = planner.run().unwrap();
            let probe = planner.partial_resource.outer_probe.as_ref().unwrap();
            let post = probe
                .seal(&planner.facts, &planner.resource_deferred)
                .expect(
                    "one actual outer identity over both edges and original lexical retirement",
                );
            assert_eq!(post.target(), PlannerDropTarget::Named(outer));
            assert!(planner.partial_resource.loop_receipts.is_empty());
            assert!(planner.partial_resource.mixed_loop_plans.is_none());
            let without_post: Vec<_> = planner
                .facts
                .iter()
                .copied()
                .filter(|row| *row != post)
                .collect();
            assert!(
                probe
                    .seal(&without_post, &planner.resource_deferred)
                    .is_none()
            );
        });
    }
}

#[test]
fn lp01_outer_break_observes_raw_edges_and_actual_header_exit() {
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(SOURCE.matches(jump).count(), 1);
    let source = SOURCE.replacen(jump, r#"if (i == 3) { println("jump"); break }"#, 1);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-break-raw.ko", &source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().is_empty(), "ordinary route stays closed");
        let outer = fixture.local(0, "outer");
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty());
            let formed = fixture.expression(0, r#"Guard("drop ${i}")"#);
            let mut locals = checker.parsed.ast().items().iter().filter_map(|(_, row)| {
                let crate::parser::Item::Variable {
                    name, initializer, ..
                } = row.payload()
                else {
                    return None;
                };
                if *initializer == formed {
                    checker.marker_symbol(*name).copied()
                } else {
                    None
                }
            });
            let carrier = locals.next().expect("typed carrier local");
            assert!(locals.next().is_none());
            use super::super::super::partial_resource::fresh_loop::outer_observation::Probe;
            assert!(
                Probe::checked(checker, outer, None, carrier).is_some(),
                "the typed Break shape is now recognized; the ordinary test still cannot publish a plan"
            );
            assert!(Probe::checked_break_diagnostic(checker, carrier, outer).is_none());
            let probe = Probe::checked_break_diagnostic(checker, outer, carrier)
                .expect("typed lexical outer and carrier");
            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.partial_resource.outer_probe = Some(Box::new(probe));
            let planner = planner.run().unwrap();
            let probe = planner.partial_resource.outer_probe.as_ref().unwrap();
            let post = probe
                .observed_break_post(&planner.facts, &planner.resource_deferred)
                .expect(
                    "one actual outer identity on break, natural, and ordinary header exit with original lexical retirement",
                );
            assert_eq!(post.target(), PlannerDropTarget::Named(outer));
            assert!(planner.partial_resource.loop_receipts.is_empty());
            assert!(planner.partial_resource.mixed_loop_plans.is_none());
            let without_post: Vec<_> = planner
                .facts
                .iter()
                .copied()
                .filter(|row| *row != post)
                .collect();
            assert!(
                probe
                    .observed_break_post(&without_post, &planner.resource_deferred)
                    .is_none()
            );
        });
    }
}

// Source-evaluation trace only. In particular, the zero-round source still has
// an authored loop body to analyze: none of these observations are runtime counts.
#[test]
fn lp01_common_tail_observes_original_outer_direct_call_retirement() {
    use super::super::origin_probe::{BranchRole, Event, WhileRole};
    use crate::ownership_checking::{
        LoanKind, UnitDropPoint, UnitIterationCleanupAction as Action, UnitLoanTarget,
    };
    use crate::type_checking::{BuiltinType, ParameterMode, UnitCallTarget};
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    let anchor = "        take = !take\n";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    let source = SOURCE.replacen(anchor, "        show(outer)\n        take = !take\n", 1);
    for (limit, guard) in [(0, 3), (4, 3), (4, 2)] {
        let text = source
            .replace("i < 4", &format!("i < {limit}"))
            .replace("i == 3", &format!("i == {guard}"));
        let mut occurrences = text.match_indices("show(outer)");
        let common = occurrences.next().unwrap().0;
        let lexical_tail = occurrences.next().unwrap().0;
        assert!(common < lexical_tail && occurrences.next().is_none());
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("lp01-outer-common-borrow.ko", &text, rooted);
            let owned = fixture.shared();
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let outer = fixture.local(0, "outer");
            with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
                let _ = checker.run().unwrap();
                assert!(checker.diagnostics.is_empty());
                let ast = checker.parsed.ast();
                let mut matching = ast.expressions().iter().filter_map(|(id, row)| {
                    (row.span().start() == common
                        && fixture.sources.slice(row.span()) == Ok("show(outer)"))
                    .then_some(id)
                });
                let call = checker.unit_expression(matching.next().expect("exact common call"));
                assert!(matching.next().is_none());
                let crate::parser::Expression::Call { arguments, .. } =
                    ast.expressions().get(call.expression()).unwrap().payload()
                else {
                    panic!("authored direct call")
                };
                let [argument] = arguments.as_slice() else {
                    panic!("one argument")
                };
                let arg = checker.unit_expression(argument.value);
                let arg_span = ast.expressions().get(argument.value).unwrap().span();
                assert_eq!(fixture.sources.slice(arg_span), Ok("outer"));
                let place = checker.place(argument.value).unwrap().unwrap();
                assert!(place.is_root() && place.root() == outer);
                let descriptor = checker.typed.call(call).unwrap();
                let UnitCallTarget::Declaration(target) = descriptor.target() else {
                    panic!("actual source target")
                };
                let declaration = &checker.names.index().declarations()[target.index()];
                assert_eq!(declaration.id(), target);
                assert_eq!(declaration.source_unit(), checker.source_unit);
                let signature = checker
                    .typed
                    .signatures()
                    .declaration(target)
                    .unwrap()
                    .callable()
                    .unwrap();
                let [formal] = signature.parameters() else {
                    panic!("one declared formal")
                };
                let [mapping] = descriptor.arguments() else {
                    panic!("one selected mapping")
                };
                assert_eq!(mapping.parameter_index(), 0);
                assert_eq!(mapping.argument_index(), 0);
                assert_eq!(mapping.mode(), ParameterMode::Borrow);
                assert_eq!(formal.mode(), ParameterMode::Borrow);
                assert_eq!(mapping.parameter_type(), formal.ty());
                assert_eq!(checker.typed.symbol_type(outer), Some(formal.ty()));
                assert!(descriptor.receiver().is_none() && descriptor.borrow_return().is_none());
                assert_eq!(
                    Some(descriptor.return_type()),
                    checker.typed.types().builtin(BuiltinType::Unit)
                );
                assert!(owned.call_site_was_entered(call) && owned.call_argument_completed(arg));
                assert_eq!(owned.call_may_dispatch(call), Some(true));
                let loans: Vec<_> = owned
                    .loans()
                    .iter()
                    .filter(|loan| loan.call() == call)
                    .collect();
                let [loan] = loans.as_slice() else {
                    panic!("actual loan: {loans:?}")
                };
                assert_eq!(loan.argument(), arg);
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert_eq!(loan.target(), &UnitLoanTarget::Place(place));
                assert_eq!(
                    fixture.sources.slice(loan.parameter_span().unwrap()),
                    Ok("item: Guard")
                );

                let mut planner = super::super::super::DropPlanner::new(
                    checker,
                    super::super::super::liveness::build(checker, true).unwrap(),
                );
                planner.origin_probe = Some(Vec::new());
                let observed = planner.run().unwrap();
                let events = observed.origin_probe.as_ref().unwrap();
                let point = UnitDropPoint::CallReturn(call);
                let rows: Vec<_> = observed
                    .iteration_actions
                    .iter()
                    .filter_map(|(at, action)| {
                        (at.into_unit(checker.source_unit) == point).then_some(action)
                    })
                    .collect();
                let ends: Vec<_> = observed
                    .direct_call_loan_ends()
                    .into_iter()
                    .filter(|end| end.loan().call() == call)
                    .collect();
                let post: Vec<_> = observed
                    .facts
                    .iter()
                    .filter(|row| row.target() == PlannerDropTarget::Named(outer))
                    .collect();
                eprintln!(
                    "LP-01 rooted={rooted} limit={limit} guard={guard} source-call={call:?} loan={loan:?} CallReturn rows={rows:?} ends={ends:?} outer rows={post:?} deferred={:?}",
                    observed.resource_deferred
                );
                // All recorded rows at the source point, NOT an ActionHandle
                // before/after cut and NOT a snapshot of the live Arc generation.
                assert_eq!(rows, [&Action::EndCallLoan((*loan).clone())]);
                let [end] = ends.as_slice() else {
                    panic!("one actual call end")
                };
                assert_eq!(end.loan(), *loan);
                assert_eq!(end.point(), point);
                assert_eq!(end.preceding_drops(), 0);
                assert_eq!(end.preceding_call_loan_ends(), 0);
                let [post] = post.as_slice() else {
                    panic!("one original outer drop")
                };
                assert!(matches!(
                    post.point(),
                    super::super::super::PlannerDropPoint::AfterStatement(_)
                ));
                let original_birth =
                    checker.unit_expression(fixture.expression(0, r#"Guard("drop outer")"#));
                let split = checker.unit_expression(
                    fixture.expression(0, r#"if (take) { sink(item) } else { println("retain") }"#),
                );
                let guard_expr = checker.unit_expression(fixture.expression(
                    0,
                    &format!(r#"if (i == {guard}) {{ println("jump"); continue }}"#),
                ));
                let index = |predicate: &dyn Fn(&Event) -> bool| {
                    let hits: Vec<_> = events
                        .iter()
                        .enumerate()
                        .filter_map(|(idx, event)| predicate(event).then_some(idx))
                        .collect();
                    assert_eq!(hits.len(), 1, "one real trace event: {events:?}");
                    hits[0]
                };
                let born = index(
                    &|event| matches!(event, Event::Bound(root, init) if *root == outer && *init == original_birth),
                );
                let join = index(
                    &|event| matches!(event, Event::Branch { control, role: BranchRole::JoinInputs(2) } if *control == split),
                );
                let registered = index(
                    &|event| matches!(event, Event::BorrowRegistered(actual) if actual == *loan),
                );
                let ended = index(
                    &|event| matches!(event, Event::DirectBorrowEnded { loan: actual, point: p } if actual == *loan && *p == point),
                );
                let guard_enter = index(
                    &|event| matches!(event, Event::Branch { control, role: BranchRole::Enter(0) } if *control == guard_expr),
                );
                let body_enter = index(&|event| {
                    matches!(
                        event,
                        Event::WhileTraversal {
                            role: WhileRole::BodyEnter,
                            ..
                        }
                    )
                });
                let body_exit = index(&|event| {
                    matches!(
                        event,
                        Event::WhileTraversal {
                            role: WhileRole::BodyExit(_),
                            ..
                        }
                    )
                });
                let dropped = index(
                    &|event| matches!(event, Event::Dropped(row) if *row == post.into_unit(checker.source_unit)),
                );
                assert!(
                    born < body_enter
                        && body_enter < join
                        && join < registered
                        && registered < ended
                        && ended < guard_enter
                        && guard_enter < body_exit
                        && body_exit < dropped
                );
                assert!(!events.iter().any(|event| matches!(event, Event::Moved { source, .. } | Event::Applied { root: source, .. } if *source == outer)));
                assert!(!observed.resource_deferred.is_empty());
                assert!(observed.partial_resource.loop_receipts.is_empty());
                assert!(observed.partial_resource.mixed_loop_plans.is_none());
            });
        }
    }
}
