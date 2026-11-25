//! Unit checker snapshots: per-arm state before join, conservative state after join.
//! These are not guarded lowering facts; the Single test remains the guarded-cleanup-plan oracle.
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

use super::super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Flows, State};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind,
        compilation_unit::formed_tests::Fixture,
    },
    parser::Expression,
    type_checking::UnitExpressionId,
};

pub(in super::super) struct Snapshot {
    closures: BTreeMap<UnitSymbolId, BTreeSet<UnitExpressionId>>,
    closure_captures: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
    pending_closure_calls: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
    loans: Vec<ActiveLoan>,
}

impl Snapshot {
    fn new(state: &State) -> Self {
        Self {
            closures: state.closures.clone(),
            closure_captures: state.closure_captures.clone(),
            pending_closure_calls: state.pending_closure_calls.clone(),
            loans: state.loans.clone(),
        }
    }
}

enum Event {
    Branch(UnitExpressionId, usize, Snapshot),
    Formation(UnitExpressionId, Snapshot),
    CallReturn(UnitExpressionId, Snapshot, Snapshot, Vec<ActiveLoan>),
    Removed(ActiveLoan),
    Break(UnitExpressionId, Snapshot),
}

thread_local! {
    static EVENTS: RefCell<Option<Vec<Event>>> = const { RefCell::new(None) };
    static SELECTION: std::cell::Cell<Option<(UnitExpressionId, usize)>> = const { std::cell::Cell::new(None) };
}

fn record(event: impl FnOnce() -> Event) {
    EVENTS.with_borrow_mut(|events| {
        if let Some(events) = events {
            events.push(event());
        }
    });
}

fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<Event>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EVENTS.with_borrow_mut(|events| *events = None);
        }
    }
    EVENTS.with_borrow_mut(|events| {
        assert!(events.is_none());
        *events = Some(Vec::new());
    });
    let _reset = Reset;
    let result = run();
    (
        result,
        EVENTS.with_borrow_mut(|events| events.take().unwrap()),
    )
}

pub(in super::super) fn branch(control: UnitExpressionId, arm: usize, flows: &Flows) -> bool {
    if let Some(state) = &flows.next {
        record(|| Event::Branch(control, arm, Snapshot::new(state)));
    }
    // Tests can replay one continuation without turning the ordinary union
    // into a guard. Both source arms are still checked by the real checker.
    SELECTION
        .get()
        .is_none_or(|(selected_control, selected_arm)| {
            control != selected_control || arm == selected_arm
        })
}

pub(in super::super) fn removed(loan: &ActiveLoan) {
    record(|| Event::Removed(loan.clone()));
}

pub(in super::super) struct CallInput {
    state: Snapshot,
    event_start: usize,
}

#[derive(Clone)]
pub(in super::super) struct SelectedReturn {
    pub(in super::super) call: UnitExpressionId,
    pub(in super::super) provider: crate::type_checking::UnitStatementId,
    pub(in super::super) provider_loan_stayed_active: bool,
    pub(in super::super) selected_children: Vec<UnitExpressionId>,
    pub(in super::super) removed: Vec<ActiveLoan>,
}

pub(in super::super) fn observe_selected_return<T>(
    control: UnitExpressionId,
    arm: usize,
    call: UnitExpressionId,
    wrapper: UnitExpressionId,
    provider: crate::type_checking::UnitStatementId,
    run: impl FnOnce() -> T,
) -> (T, SelectedReturn) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SELECTION.set(None);
        }
    }
    assert!(SELECTION.replace(Some((control, arm))).is_none());
    let _reset = Reset;
    let (result, trace) = capture(run);
    let iter_loan = |state: &Snapshot| {
        state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::IterationElement(provider))
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut selected = trace.into_iter().filter_map(|event| match event {
        Event::CallReturn(at, before, after, removed) if at == call => {
            let original = iter_loan(&before);
            Some(SelectedReturn {
                call: at,
                provider,
                provider_loan_stayed_active: original.len() == 1 && original == iter_loan(&after),
                selected_children: before
                    .closure_captures
                    .get(&wrapper)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect(),
                removed,
            })
        }
        _ => None,
    });
    let evidence = selected.next().expect("one real selected return");
    assert!(selected.next().is_none());
    (result, evidence)
}

pub(in super::super) fn formation(lambda: UnitExpressionId, state: &State) {
    record(|| Event::Formation(lambda, Snapshot::new(state)));
}

pub(in super::super) fn call_input(flows: &Flows) -> Option<CallInput> {
    EVENTS.with_borrow(|events| {
        let event_start = events.as_ref()?.len();
        Some(CallInput {
            state: Snapshot::new(flows.next.as_ref()?),
            event_start,
        })
    })
}

pub(in super::super) fn call_return(
    call: UnitExpressionId,
    before: Option<CallInput>,
    flows: &Flows,
) {
    if let (Some(before), Some(after)) = (before, &flows.next) {
        EVENTS.with_borrow_mut(|events| {
            let Some(events) = events else {
                return;
            };
            let removed = events[before.event_start..]
                .iter()
                .filter_map(|event| match event {
                    Event::Removed(loan) => Some(loan.clone()),
                    _ => None,
                })
                .collect();
            events.push(Event::CallReturn(
                call,
                before.state,
                Snapshot::new(after),
                removed,
            ));
        });
    }
}

pub(in super::super) fn break_edge(jump: UnitExpressionId, state: &State) {
    record(|| Event::Break(jump, Snapshot::new(state)));
}

fn capture_loans(state: &Snapshot) -> Vec<&ActiveLoan> {
    state
        .loans
        .iter()
        .filter(|loan| matches!(loan.owner, ActiveLoanOwner::Closure(_)))
        .collect()
}

#[test]
fn branch_capture_enters_wrapper_and_leaves_checker_at_call_return_before_break() {
    const SOURCE: &str = "fun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) {\nvar g: () -> Unit = {}\nif (flag) { g = ({ read(n) }) } else { g = ({}) }\nval f: move () -> Unit = move { g() }\nval used = f()\nbreak } }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("iteration.ko", SOURCE, rooted);
        let unit = fixture.source(0);
        let expr = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
        let group_inner = |text| {
            let group = expr(text);
            let ast = fixture.parsed[0].ast();
            match ast.expressions().get(group.expression()).unwrap().payload() {
                Expression::Group { expression } => UnitExpressionId::new(unit, *expression),
                other => panic!("expected grouped lambda: {other:?}"),
            }
        };
        let yes = group_inner("({ read(n) })");
        let no = group_inner("({})");
        assert_ne!(yes, no);
        let control = expr("if (flag) { g = ({ read(n) }) } else { g = ({}) }");
        let wrapper = expr("move { g() }");
        let call = expr("f()");
        let jump = expr("break");
        let g = fixture.local(0, "g");
        let (owned, events) = capture(|| fixture.shared());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert!(owned.clone().validate().is_ok());
        let [provider] = owned.iterations() else {
            panic!("expected one iteration provider")
        };
        let [element] = provider.bindings() else {
            panic!("expected the element binding")
        };
        let n = element.symbol();
        assert_eq!(fixture.sources.slice(element.declaration_span()), Ok("n"));
        assert_eq!(
            element.declaration_span().start(),
            SOURCE.find("for (n").unwrap() + "for (".len()
        );
        let relevant = events
            .iter()
            .filter(|event| match event {
                Event::Branch(at, ..) => *at == control,
                Event::Formation(at, ..) => *at == wrapper,
                Event::CallReturn(at, ..) => *at == call,
                Event::Break(at, ..) => *at == jump,
                Event::Removed(_) => false,
            })
            .collect::<Vec<_>>();
        let [
            Event::Branch(_, 0, left),
            Event::Branch(_, 1, right),
            Event::Formation(_, formed),
            Event::CallReturn(_, before, after, removed),
            Event::Break(_, breaking),
        ] = relevant.as_slice()
        else {
            panic!("expected exact normal arm/formation/call/break sequence")
        };
        assert_eq!(left.closures[&g], BTreeSet::from([yes]));
        assert_eq!(right.closures[&g], BTreeSet::from([no]));
        let left_loans = capture_loans(left);
        let &[loan] = left_loans.as_slice() else {
            panic!("expected one true-arm capture loan, got {left_loans:?}");
        };
        assert_eq!(loan.owner, ActiveLoanOwner::Closure(yes));
        assert_eq!(loan.kind, LoanKind::Shared);
        let ActiveLoanTarget::Place(place) = &loan.target else {
            panic!("expected shared element place")
        };
        assert_eq!(place.root(), n);
        assert_eq!(fixture.sources.slice(loan.origin), Ok("n"));
        assert_eq!(
            loan.origin.start(),
            SOURCE.find("read(n)").unwrap() + "read(".len()
        );
        assert!(!loan.reserved);
        assert!(
            capture_loans(right).is_empty(),
            "false arm does not form an element capture loan"
        );
        // The wrapper receives *both* possible origins in the joined checker
        // state. This is not a claim that both live on one concrete execution.
        let alternatives = BTreeSet::from([yes, no]);
        assert_eq!(formed.closure_captures[&wrapper], alternatives);
        assert_eq!(
            before.pending_closure_calls[&call],
            BTreeSet::from([wrapper])
        );
        assert_eq!(before.closure_captures[&wrapper], alternatives);
        assert_eq!(capture_loans(before), [loan]);
        assert!(!after.pending_closure_calls.contains_key(&call));
        assert!(!after.closure_captures.contains_key(&wrapper));
        assert_eq!(removed, &[(*loan).clone()]);
        assert!(capture_loans(after).is_empty());
        assert!(capture_loans(breaking).is_empty());
        let statement = provider.descriptor().statement();
        let end = |state: &Snapshot| {
            state
                .loans
                .iter()
                .filter(|loan| loan.owner == ActiveLoanOwner::IterationElement(statement))
                .count()
        };
        assert_eq!(end(before), 1);
        assert_eq!(end(after), 1);
        assert_eq!(
            end(breaking),
            1,
            "the element permission is still live entering break"
        );
        let exit = provider
            .exits()
            .iter()
            .find(|exit| exit.kind() == UnitIterationExitKind::Break(jump))
            .expect("a real break exit");
        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
        assert!(exit.actions().contains(&Action::EndElement(statement)));
    }
}
