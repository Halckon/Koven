//! Diagnostic-only exact planner observations for the public CB-01 two-site input.
use super::super::origin_probe::Event;
use super::*;
use crate::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanFact, UnitLoanTarget},
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId},
};

#[test]
fn cb01_two_sync_sites_observe_actual_call_ends_and_terminal_owner_drop() {
    let source =
        super::super::super::super::tests::selected_capture_probe::cb01_two_sync_sites_source();
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("cb01-two-sites.ko", &source, rooted);
        let unit = fixture.source(0);
        let id = |source| UnitExpressionId::new(unit, fixture.expression(0, source));
        let calls = [id("invoke(times, selected)"), id("invoke(2, selected)")];
        let chosen = fixture.local(0, "selected");
        let roots = [fixture.local(0, "a"), fixture.local(0, "b")];
        let reads = [id("a.marker"), id("b.marker")];
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let ast = fixture.parsed[0].ast();
        let site_loans = calls.map(|call| {
            assert!(owned.call_site_was_entered(call));
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let Expression::Call { arguments, .. } = ast.expressions().get(call.expression()).unwrap().payload() else {
                panic!("authored direct call");
            };
            let [scalar, callback] = arguments.as_slice() else { panic!("two operands") };
            let descriptor = fixture.typed.types().call(call).unwrap();
            let [scalar_param, callback_param] = descriptor.arguments() else { panic!("two resolved parameters") };
            for (slot, param) in [scalar_param, callback_param].into_iter().enumerate() {
                assert_eq!(param.parameter_index(), slot);
                assert_eq!(param.argument_index(), slot);
                assert_eq!(param.mode(), ParameterMode::Borrow);
                assert!(!param.crosses_thread());
            }
            let arguments = [scalar.value, callback.value].map(|arg| UnitExpressionId::new(unit, arg));
            let loans = arguments.map(|argument| {
                assert!(owned.call_argument_completed(argument));
                let matches = owned.loans().iter().filter(|loan| loan.call() == call && loan.argument() == argument).collect::<Vec<_>>();
                let [loan] = matches.as_slice() else { panic!("actual exact loan for {argument:?}: {matches:?}") };
                assert_eq!(loan.kind(), LoanKind::Shared);
                (*loan).clone()
            });
            let scalar_node = ast.expressions().get(scalar.value).unwrap();
            if call == calls[0] {
                let [reference] = fixture.names.names().references_at(unit, scalar_node.span()) else { panic!("original scalar formal reference") };
                let UnitReferenceTarget::Symbol(formal) = reference.target() else { panic!("actual formal symbol") };
                assert!(matches!(loans[0].target(), UnitLoanTarget::Place(place) if place.is_root() && place.root()==*formal));
            } else {
                assert_eq!(fixture.sources.slice(scalar_node.span()), Ok("2"));
                assert_eq!(loans[0].target(), &UnitLoanTarget::Temporary(arguments[0]));
            }
            assert!(matches!(loans[1].target(), UnitLoanTarget::Place(place) if place.is_root() && place.root()==chosen));
            loans
        });
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.origin_probe = Some(Vec::new());
            let observed = planner.run().unwrap();
            let events = observed.origin_probe.as_ref().expect("actual origin trace");
            let relevant = events.iter().filter(|event| match event {
                Event::BorrowRegistered(loan) | Event::PendingBorrowRemoved { loan, .. } | Event::DirectBorrowEnded { loan, .. } => calls.contains(&loan.call()),
                Event::Dropped(row) => matches!(row.target(), UnitDropTarget::Named(symbol) if symbol==chosen || roots.contains(&symbol)),
                _ => false,
            }).collect::<Vec<_>>();
            eprintln!(
                "CB-01 two-site rooted={rooted}: raw lifecycle={relevant:#?}, published drops={:?}, generic direct-call-end table={:?}",
                owned.drops(),
                owned.direct_call_loan_ends()
            );
            let exact = |predicate: &dyn Fn(&Event) -> bool| {
                let hits = events
                    .iter()
                    .enumerate()
                    .filter_map(|(at, event)| predicate(event).then_some(at))
                    .collect::<Vec<_>>();
                assert_eq!(hits.len(), 1, "expected unique real event: {relevant:#?}");
                hits[0]
            };
            let registered = |loan: &UnitLoanFact| {
                exact(&|event| matches!(event, Event::BorrowRegistered(actual) if actual == loan))
            };
            // Both normal retirement paths remove the actual pending token.
            // Require exactly one removal across both events, then authenticate
            // its exact call/point. The public direct-call table is not the
            // universe of internal pending operand retirements.
            let removed = |loan: &UnitLoanFact| {
                let at = exact(&|event| {
                    matches!(event,
                    Event::PendingBorrowRemoved { loan: actual, .. }
                        | Event::DirectBorrowEnded { loan: actual, .. } if actual == loan)
                });
                match &events[at] {
                    Event::PendingBorrowRemoved { call, .. } => {
                        assert_eq!(*call, loan.call());
                    }
                    Event::DirectBorrowEnded { point, .. } => {
                        assert_eq!(*point, UnitDropPoint::CallReturn(loan.call()));
                    }
                    _ => unreachable!("exactly one retirement event was selected"),
                }
                at
            };
            let starts = site_loans
                .each_ref()
                .map(|loans| loans.each_ref().map(registered));
            let ends = site_loans
                .each_ref()
                .map(|loans| loans.each_ref().map(removed));
            for (begin, end) in starts.into_iter().zip(ends) {
                assert!(
                    begin[0] < begin[1] && begin[1] < end[0].min(end[1]),
                    "each operand is evaluated in source order and both loans start before return"
                );
            }
            assert!(
                ends[0].into_iter().max().unwrap() < starts[1].into_iter().min().unwrap(),
                "the first borrow ends before the second starts"
            );
            let chosen_drop = exact(
                &|event| matches!(event, Event::Dropped(row) if row.target()==UnitDropTarget::Named(chosen)),
            );
            let Event::Dropped(row) = &events[chosen_drop] else {
                unreachable!()
            };
            assert_eq!(row.point(), UnitDropPoint::CallReturn(calls[1]));
            assert!(
                ends[1].into_iter().max().unwrap() < chosen_drop,
                "only terminal cleanup after both last loans end"
            );
            assert!(owned.drops().contains(row));
            for (root, read) in roots.into_iter().zip(reads) {
                let root_drop = exact(
                    &|event| matches!(event, Event::Dropped(row) if row.target()==UnitDropTarget::Named(root)),
                );
                let Event::Dropped(row) = &events[root_drop] else {
                    unreachable!()
                };
                assert_eq!(row.point(), UnitDropPoint::AfterExpression(read));
                assert!(
                    chosen_drop < root_drop,
                    "retained owner drops belong to suffix member reads"
                );
                assert!(owned.drops().contains(row));
            }
        });
    }
}
