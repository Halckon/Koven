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
        LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind, compilation_unit::formed_tests::Fixture,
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
    CallReturn(UnitExpressionId, Box<[Snapshot; 2]>, Vec<ActiveLoan>),
    Removed(ActiveLoan),
    PassiveBacking(Box<super::super::replacement_choice::Witness>),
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
        Event::CallReturn(at, states, removed) if at == call => {
            let [before, after] = *states;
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
                Box::new([before.state, Snapshot::new(after)]),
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
                Event::Removed(_) | Event::PassiveBacking(..) => false,
            })
            .collect::<Vec<_>>();
        let [
            Event::Branch(_, 0, left),
            Event::Branch(_, 1, right),
            Event::Formation(_, formed),
            Event::CallReturn(_, states, removed),
            Event::Break(_, breaking),
        ] = relevant.as_slice()
        else {
            panic!("expected exact normal arm/formation/call/break sequence")
        };
        let [before, after] = states.as_ref();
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

const FRESH_BEFORE_OLD_CALL_RHS: &str = "if (flag) {
        val left: () -> Unit = { read( xs ) }
        val prior = f()
        left
    } else {
        val right: () -> Unit = { read(  xs  ) }
        val prior = f( )
        right
    }";
#[test]
fn conditional_replacement_forms_new_lease_before_calling_the_old_value() {
    let rhs = FRESH_BEFORE_OLD_CALL_RHS;
    let text = format!(
        "fun read(items: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{
    var f: () -> Unit = {{ read(xs) }}
    f = {rhs}
    val used = f(  )
}}"
    );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("coexisting-list-captures.ko", &text, rooted);
        let id = |text: &str| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let old = id("{ read(xs) }");
        let split = id(rhs);
        let f = fixture.local(0, "f");
        let xs = fixture.symbol(0, "xs");
        let [(left, left_call), (right, right_call)] = [
            (id("{ read( xs ) }"), id("f()")),
            (id("{ read(  xs  ) }"), id("f( )")),
        ];
        let last = id("f(  )");
        let (facts, events) = capture(|| fixture.shared());
        for (arm, (fresh, call)) in [(left, left_call), (right, right_call)]
            .into_iter()
            .enumerate()
        {
            let relevant = events
                .iter()
                .filter(|event| match event {
                    Event::Formation(at, _) => *at == fresh,
                    Event::CallReturn(at, ..) => *at == call,
                    Event::Branch(at, index, _) => *at == split && *index == arm,
                    _ => false,
                })
                .collect::<Vec<_>>();
            let [
                Event::Formation(_, formed),
                Event::CallReturn(_, call_states, retired),
                Event::Branch(_, _, delivered),
            ] = relevant[..]
            else {
                panic!(
                    "rooted={rooted} arm={arm}: missing formation→old call→normal tail; events={}, diagnostics={:?}, deferred={:?}",
                    relevant.len(),
                    facts.diagnostics(),
                    facts.deferred()
                );
            };
            let [call_entry, call_return] = call_states.as_ref();
            let lease = |state: &Snapshot, formation, point| {
                let loans = state
                    .loans
                    .iter()
                    .filter(|loan| loan.owner == ActiveLoanOwner::Closure(formation))
                    .collect::<Vec<_>>();
                let [loan] = loans[..] else {
                    panic!(
                        "rooted={rooted} arm={arm} {point}: expected one lease for {formation:?}; actual loans={:?}, closures={:?}",
                        state.loans, state.closures
                    );
                };
                assert_eq!(loan.kind, LoanKind::Shared);
                assert!(!loan.reserved);
                assert!(
                    matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == xs)
                );
                loan.clone()
            };
            assert_eq!(formed.closures.get(&f), Some(&BTreeSet::from([old])));
            let old_lease = lease(formed, old, "fresh formation");
            let new_lease = lease(formed, fresh, "fresh formation");
            assert_ne!(old_lease, new_lease);
            assert_eq!(
                call_entry.pending_closure_calls.get(&call),
                Some(&BTreeSet::from([old])),
                "rooted={rooted} arm={arm}: old call must dispatch original held closure"
            );
            assert_eq!(lease(call_entry, old, "old call entry"), old_lease);
            assert_eq!(lease(call_entry, fresh, "old call entry"), new_lease);
            assert!(!retired.contains(&new_lease));
            assert_eq!(lease(call_return, fresh, "old call return"), new_lease);
            assert_eq!(lease(delivered, fresh, "selected normal tail"), new_lease);
        }
        assert!(
            facts.diagnostics().is_empty() && facts.deferred().is_empty(),
            "rooted={rooted}: {:?}, {:?}",
            facts.diagnostics(),
            facts.deferred()
        );
        let relevant = facts.drops().iter().filter(|drop| {
            matches!(drop.target(), UnitDropTarget::Named(name) if name == f || name == xs)
        }).map(|drop| (drop.target(), drop.point())).collect::<Vec<_>>();
        assert_eq!(
            relevant,
            [
                (
                    UnitDropTarget::Named(f),
                    UnitDropPoint::AfterExpression(split)
                ),
                (UnitDropTarget::Named(f), UnitDropPoint::CallReturn(last)),
                (UnitDropTarget::Named(xs), UnitDropPoint::CallReturn(last)),
            ]
        );
        assert!(facts.validate().is_ok());
    }
}

pub(in super::super) fn passive_backing_witness(
    witness: &super::super::replacement_choice::Witness,
) {
    record(|| Event::PassiveBacking(Box::new(witness.clone())));
}

#[test]
fn common_backing_witness_is_limited_to_the_same_original_source() {
    use crate::{
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoweringFacts},
        type_checking::UnitStatementId,
    };
    for same_root in [true, false] {
        let rhs = if same_root {
            FRESH_BEFORE_OLD_CALL_RHS.to_owned()
        } else {
            FRESH_BEFORE_OLD_CALL_RHS.replace("read(  xs  )", "read(  ys  )")
        };
        let text = format!("fun read(items: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {{
    var f: () -> Unit = {{ read(xs) }}
    f = {rhs}
    val used = f(  )
}}");
        for rooted in [false, true] {
            let (fixture, source_index) = if rooted {
                (
                    Fixture::new(&[
                        ("a-prior.ko", "fun prior(own input: String): Unit {}"),
                        ("b-common-backing.ko", &text),
                    ]),
                    1,
                )
            } else {
                (
                    Fixture::standard_source("b-common-backing.ko", &text, false),
                    0,
                )
            };
            let source = fixture.source(source_index);
            let xs = fixture.symbol(source_index, "xs");
            let f = fixture.local(source_index, "f");
            let id =
                |text: &str| UnitExpressionId::new(source, fixture.expression(source_index, text));
            let (owned, events) = capture(|| fixture.shared());
            assert!(
                owned.diagnostics().is_empty() && owned.deferred().is_empty(),
                "rooted={rooted}, same_root={same_root}: {:?}, {:?}",
                owned.diagnostics(),
                owned.deferred()
            );
            let candidates = events
                .iter()
                .filter_map(|event| match event {
                    Event::PassiveBacking(witness) => Some(witness),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if same_root {
                let [witness] = candidates[..] else {
                    panic!(
                        "rooted={rooted}: one actual checker witness, got {}",
                        candidates.len()
                    );
                };
                assert_eq!(witness.site.rhs, id(&rhs));
                assert_eq!(witness.site.final_call, id("f(  )"));
                assert_eq!(witness.site.root, f);
                let scope = UnitStatementId::new(source, witness.site.scope);
                let projected = UnitLoweringFacts::common_backing_cleanup(&owned, scope)
                    .expect("validated read-only common backing projector");
                assert!(UnitLoweringFacts::replacement_choice_cleanup(&owned, scope).is_none());
                assert_eq!(projected.owners(), (f, xs));
                assert_eq!(projected.earlier(), witness.site.old.formation);
                assert_eq!(
                    projected.branches(),
                    witness.site.arms.each_ref().map(|arm| [
                        arm.replacement.formation,
                        arm.old_call,
                        arm.result,
                    ])
                );
                let rows = projected.rows();
                assert!(rows[0].0 < rows[1].0 && rows[1].0 < rows[2].0);
                if rooted {
                    let prior_input = fixture.symbol(0, "input");
                    let prior = owned
                        .drops()
                        .iter()
                        .position(|row| row.target() == UnitDropTarget::Named(prior_input))
                        .expect("earlier source emits a real drop");
                    assert!(prior < rows[0].0, "proof must use unit-wide drop ordinals");
                }
                for (ordinal, row) in rows {
                    assert_eq!(owned.drops().get(*ordinal), Some(row));
                }
                assert_eq!(
                    rows.map(|(_, row)| row.target()),
                    [
                        UnitDropTarget::Named(f),
                        UnitDropTarget::Named(f),
                        UnitDropTarget::Named(xs),
                    ]
                );
                let [left, right] = &witness.result_loans;
                assert_ne!(left, right);
                assert_ne!(&witness.old_loan, left);
                assert_ne!(&witness.old_loan, right);
                for (arm, loan) in witness.site.arms.iter().zip(&witness.result_loans) {
                    assert_eq!(arm.replacement.source, xs);
                    assert_eq!(
                        loan.owner,
                        ActiveLoanOwner::Closure(arm.replacement.formation)
                    );
                    assert_eq!(loan.kind, LoanKind::Shared);
                    assert!(!loan.reserved);
                    assert!(
                        matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == xs)
                    );
                }
                let drops = owned
                    .drops()
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(xs))
                    .collect::<Vec<_>>();
                let [drop] = drops[..] else {
                    panic!("one actual xs drop: {drops:?}");
                };
                assert_eq!(
                    drop.point(),
                    UnitDropPoint::CallReturn(witness.site.final_call),
                    "backing survives the complete selected holder use"
                );
            } else {
                assert!(owned.common_backing_cleanups.is_empty());
                assert!(
                    candidates.is_empty(),
                    "different backing cannot authorize common custody"
                );
            }
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn common_backing_is_not_retired_by_a_nested_explicit_block() {
    use crate::ownership_checking::UnitLoweringFacts;
    let rhs = FRESH_BEFORE_OLD_CALL_RHS;
    let text = format!(
        "fun read(items: List<Int>) {{}}
fun run(own xs: List<Int>, flag: Boolean) {{
    block {{
        var f: () -> Unit = {{ read(xs) }}
        f = {rhs}
        val used = f(  )
    }}
    read(   xs   )
}}"
    );
    let layouts = [false, true].map(|rooted| {
        let fixture = Fixture::standard_source("nested-backing-stays-live.ko", &text, rooted);
        let id = |text: &str| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let backing = fixture.symbol(0, "xs");
        let (owned, events) = capture(|| fixture.shared());
        let witnessed = events
            .iter()
            .any(|event| matches!(event, Event::PassiveBacking(_)));
        let projected = events.iter().any(|event| {
            if let Event::PassiveBacking(witness) = event {
                let scope = crate::type_checking::UnitStatementId::new(
                    fixture.source(0),
                    witness.site.scope,
                );
                owned.common_backing_cleanup(scope).is_some()
            } else {
                false
            }
        });
        let points = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(backing))
            .map(|row| row.point())
            .collect::<Vec<_>>();
        (
            rooted,
            witnessed,
            projected,
            points,
            id("f(  )"),
            id("read(   xs   )"),
            owned.validate().is_ok(),
        )
    });
    for (rooted, witnessed, projected, points, final_holder, outer_read, validated) in &layouts {
        assert!(
            *validated
                && !witnessed
                && !projected
                && !points.contains(&UnitDropPoint::CallReturn(*final_holder))
                && points.as_slice() == [UnitDropPoint::CallReturn(*outer_read)],
            "rooted={rooted}: no early backing teardown, exactly one release at the enclosing read: {layouts:?}",
        );
    }
}

// Exactly the public CB-01 two-site derivative, without a lowering/export hook.
pub(in super::super) fn cb01_two_sync_sites_source() -> String {
    const ORIGINAL: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
    ));
    let needle = "    invoke(times, selected)\n";
    assert_eq!(ORIGINAL.matches(needle).count(), 1);
    let source = ORIGINAL.replace(
        needle,
        "    invoke(times, selected)\n    println(\"between\")\n    invoke(2, selected)\n",
    );
    let (prefix, _) = source.split_once("\nfun main(): Unit").unwrap();
    format!("{prefix}\nfun main(): Unit {{\n    probe(true, 1)\n    probe(false, 0)\n}}\n")
}

#[test]
fn cb01_two_sync_sites_observe_actual_capture_lifetime() {
    let source = cb01_two_sync_sites_source();
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("cb01-two-sites.ko", &source, rooted);
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let calls = [id("invoke(times, selected)"), id("invoke(2, selected)")];
        let chosen = fixture.local(0, "selected");
        let formations = [id("{ emit(a) }"), id("{ emit(b) }")];
        let roots = [fixture.local(0, "a"), fixture.local(0, "b")];
        let alternatives = BTreeSet::from(formations);
        let (owned, events) = capture(|| fixture.shared());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let returns = events
            .iter()
            .filter_map(|event| match event {
                Event::CallReturn(call, states, removed) if calls.contains(call) => {
                    Some((*call, states.as_ref(), removed))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let [
            (first, [first_before, first_after], first_removed),
            (last, [last_before, last_after], last_removed),
        ] = returns.as_slice()
        else {
            panic!(
                "rooted={rooted}: expected two actual normal consumer returns, count={}",
                returns.len()
            );
        };
        assert_eq!([*first, *last], calls);
        let exact_capture = |state: &Snapshot, index: usize| {
            let candidates = state
                .loans
                .iter()
                .filter(|loan| loan.owner == ActiveLoanOwner::Closure(formations[index]))
                .collect::<Vec<_>>();
            assert_eq!(
                candidates.len(),
                1,
                "rooted={rooted}, arm={index}: {candidates:?}"
            );
            let loan = candidates[0];
            assert_eq!(loan.kind, LoanKind::Shared);
            assert!(!loan.reserved);
            assert!(
                matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == roots[index])
            );
            loan.clone()
        };
        for (index, call) in calls.into_iter().enumerate() {
            assert!(owned.call_site_was_entered(call));
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let before = [first_before, last_before][index];
            assert_eq!(before.pending_closure_calls.get(&call), Some(&alternatives));
            let after = [first_after, last_after][index];
            assert!(!after.pending_closure_calls.contains_key(&call));
        }
        // The conservative union after the first return still preserves both
        // original alternatives; neither branch has been chosen by this probe.
        assert_eq!(first_before.closures.get(&chosen), Some(&alternatives));
        assert_eq!(first_after.closures.get(&chosen), Some(&alternatives));
        let incoming = [
            exact_capture(first_before, 0),
            exact_capture(first_before, 1),
        ];
        assert_eq!(
            [exact_capture(first_after, 0), exact_capture(first_after, 1)],
            incoming
        );
        assert_eq!(
            [exact_capture(last_before, 0), exact_capture(last_before, 1)],
            incoming
        );
        assert!(
            !first_removed.iter().any(|loan| incoming.contains(loan)),
            "first return cannot retire a candidate capture: {first_removed:?}"
        );
        assert!(!last_after.closures.contains_key(&chosen));
        for loan in incoming {
            assert_eq!(
                last_removed
                    .iter()
                    .filter(|actual| **actual == loan)
                    .count(),
                1,
                "last return: {last_removed:?}"
            );
            assert!(!last_after.loans.contains(&loan));
        }
    }
}
