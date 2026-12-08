//! Exact semantic-state observations; no interpretation of the separate planner queue.
use std::cell::RefCell;

use super::super::{ActiveLoan, ActiveLoanOwner};
use crate::{
    ownership_checking::compilation_unit::formed_tests::Fixture,
    type_checking::{UnitExpressionId, UnitStatementId},
};

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Call(ActiveLoan, bool),
    Handoff(UnitExpressionId, ActiveLoan, ActiveLoan),
    BindingEnd(UnitStatementId, ActiveLoan),
}

thread_local! {
    static EVENTS: RefCell<Option<Vec<Event>>> = const { RefCell::new(None) };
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
    let value = run();
    let events = EVENTS.with_borrow_mut(|events| events.take().unwrap());
    (value, events)
}

pub(super) fn capture_retired_call_loans<T>(run: impl FnOnce() -> T) -> (T, Vec<ActiveLoan>) {
    let (result, events) = capture(run);
    let retired = events
        .into_iter()
        .filter_map(|event| match event {
            Event::Call(loan, false) => Some(loan),
            _ => None,
        })
        .collect();
    (result, retired)
}

pub(in super::super) fn before(loans: &[ActiveLoan], owner: ActiveLoanOwner) -> Vec<ActiveLoan> {
    EVENTS.with_borrow(|events| {
        if events.is_some() {
            loans
                .iter()
                .filter(|loan| loan.owner == owner)
                .cloned()
                .collect()
        } else {
            Vec::new()
        }
    })
}

pub(in super::super) fn after_call(before: Vec<ActiveLoan>, loans: &[ActiveLoan]) {
    EVENTS.with_borrow_mut(|events| {
        if let Some(events) = events {
            events.extend(before.into_iter().map(|loan| {
                let retained = loans.contains(&loan);
                Event::Call(loan, retained)
            }));
        }
    });
}

pub(in super::super) fn handoff(
    argument: UnitExpressionId,
    before: ActiveLoan,
    after: &ActiveLoan,
) {
    EVENTS.with_borrow_mut(|events| {
        if let Some(events) = events {
            events.push(Event::Handoff(argument, before, after.clone()));
        }
    });
}

pub(in super::super) fn after_binding_end(
    before: Vec<ActiveLoan>,
    loans: &[ActiveLoan],
    end: UnitStatementId,
) {
    EVENTS.with_borrow_mut(|events| {
        if let Some(events) = events {
            events.extend(
                before
                    .into_iter()
                    .filter(|loan| !loans.contains(loan))
                    .map(|loan| Event::BindingEnd(end, loan)),
            );
        }
    });
}

#[test]
fn original_metadata_alias_keeps_semantic_loan_until_reverse_binding_ends() {
    for element in ["Int", "String", "Item"] {
        let text = format!(
            "class Item(val value: Int) {{}}\nfun alias(source: View<{element}>): borrow View<{element}> from source = source\nfun observe(source: View<{element}>): Unit {{}}\nfun run(source: View<{element}>): Unit {{ borrow val parent = alias(source); borrow val child = alias(parent); observe(child); observe(parent) }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("range-loans.ko", &text, rooted);
            let (owned, events) = capture(|| fixture.shared());
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            assert!(owned.clone().validate().is_ok());
            let [parent, child] = owned.borrow_results().bindings() else {
                panic!("two original bindings");
            };
            assert!(
                parent.parent().is_none(),
                "original source is not a borrow binding"
            );
            assert_eq!(child.parent(), Some(parent.binding()));
            assert_eq!(child.origin(), parent.origin());
            assert!(owned.drops().is_empty(), "borrow metadata owns no payload");
            let [child_end, parent_end] = owned.borrow_results().ends() else {
                panic!("exact reverse endpoint pair");
            };
            assert_eq!(child_end.binding(), child.binding());
            assert_eq!(parent_end.binding(), parent.binding());
            let indexed = [
                removal_index(&owned, &events, parent, parent_end),
                removal_index(&owned, &events, child, child_end),
            ];
            assert!(indexed[1] < indexed[0], "child ends before parent");
            // An active observer must also see both ordinary calls release their own loans.
            let ordinary = ["observe(child)", "observe(parent)"]
                .map(|text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text)));
            let actual: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::Call(loan, false) => match loan.owner {
                        ActiveLoanOwner::Call(call) => Some(call),
                        _ => panic!("non-call loan in a normal call snapshot"),
                    },
                    _ => None,
                })
                .collect();
            assert_eq!(actual, ordinary);
        }
    }
}

fn removal_index(
    owned: &crate::ownership_checking::CompilationUnitOwnership,
    events: &[Event],
    binding: &crate::ownership_checking::BorrowBindingFact<
        UnitExpressionId,
        crate::name_resolution::UnitSymbolId,
        crate::ownership_checking::UnitLoanTarget,
    >,
    end: &crate::ownership_checking::BorrowBindingEndFact<
        crate::name_resolution::UnitSymbolId,
        crate::ownership_checking::UnitDropPoint,
    >,
) -> usize {
    let source = binding.source_loan().unwrap();
    let actual = owned
        .loans()
        .iter()
        .find(|loan| loan.call() == source.call() && loan.argument() == source.argument())
        .unwrap();
    assert_eq!(actual.target(), binding.origin());
    assert_eq!(source.call().source_unit(), binding.binding().source_unit());
    let found = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            Event::Handoff(argument, before, after) if *argument == source.argument() => {
                assert_eq!(before.owner, ActiveLoanOwner::Call(source.call()));
                assert_eq!(before.origin, actual.begin_span());
                let mut expected = ActiveLoan::clone(before);
                expected.owner = ActiveLoanOwner::BorrowBinding(binding.binding());
                assert_eq!(&expected, after);
                Some((index, before, after))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(handoff, before, after)] = found.as_slice() else {
        panic!("exactly one actual semantic handoff");
    };
    let retained = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Event::Call(loan, retained) if loan == *before => {
                assert!(*retained, "the semantic loan did not end with its producer");
                Some(i)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [normal_return] = retained.as_slice() else {
        panic!("exactly one completed source call");
    };
    let crate::ownership_checking::UnitDropPoint::AfterStatement(statement) = end.point() else {
        panic!("exact normal last use");
    };
    let removal = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Event::BindingEnd(actual_end, loan) if loan == *after => {
                assert_eq!(*actual_end, statement);
                Some(i)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [removed] = removal.as_slice() else {
        panic!("exactly one actual removal of that source loan");
    };
    assert!(normal_return < handoff && handoff < removed);
    *removed
}

#[test]
fn original_named_range_receivers_preserve_each_semantic_loan_until_its_own_end() {
    const RECEIVERS: &str = "borrow fun <T> List<T>.prefix(count: Int): View<T> from this = rangeView(this, 0, count)\nborrow fun <T> View<T>.prefix(count: Int): View<T> from this = rangeView(this, 0, count)\n";
    for (element, value) in [
        ("String", "\"kept\""),
        ("Item", "Item(1)"),
        ("Resource", "Resource()"),
    ] {
        let text = format!(
            "{RECEIVERS}class Item(val value: Int) {{}}\nclass Resource {{ deinit() {{}} }}\nfun alias(source: View<{element}>): borrow View<{element}> from source = source\nfun inspect(source: View<{element}>): Unit {{}}\nfun consume(own source: List<{element}>): Unit {{}}\nfun run(): Unit {{ val root = listOf({value}); borrow val parent = root.prefix(1); borrow val child = parent.prefix(1); borrow val metadata = alias(child); inspect(metadata); inspect(parent); consume(root) }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::range_receiver_source("receiver.ko", &text, rooted);
            let (owned, events) = capture(|| fixture.shared());
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            assert!(owned.clone().validate().is_ok());
            assert_eq!(
                fixture.sources.source_text(fixture.parsed[0].source_id()),
                Ok(text.as_str())
            );
            let [parent, child, metadata] = owned.borrow_results().bindings() else {
                panic!("three original semantic bindings");
            };
            assert!(parent.parent().is_none());
            assert!(child.parent().is_none(), "new descriptor remains root-flat");
            assert_eq!(metadata.parent(), Some(child.binding()));
            assert_eq!(parent.origin(), child.origin());
            assert_eq!(parent.origin(), metadata.origin());
            let [metadata_end, child_end, parent_end] = owned.borrow_results().ends() else {
                panic!("three original semantic ends");
            };
            assert_eq!(metadata_end.binding(), metadata.binding());
            assert_eq!(child_end.binding(), child.binding());
            assert_eq!(parent_end.binding(), parent.binding());
            let metadata_removed = removal_index(&owned, &events, metadata, metadata_end);
            let child_removed = removal_index(&owned, &events, child, child_end);
            let parent_removed = removal_index(&owned, &events, parent, parent_end);
            assert!(metadata_removed < child_removed && child_removed < parent_removed);
        }
    }
}

#[test]
fn named_range_source_has_one_semantic_last_use_after_two_continuing_arms() {
    use crate::{
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitPreflightFacts, UnitValueDeliveryKind,
        },
        parser::{Expression, Statement},
    };

    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let text = format!(
        "{provider}
        fun mark(n: Int): Unit {{}}
        fun observe(window: View<Int>): Unit {{}}
        fun consume(own value: List<Int>): Unit {{}}
        fun run(flag: Boolean): Unit {{
            val backing = listOf(7, 9)
            borrow val part = take(backing, 1)
            if (flag) {{ mark(1) }} else {{ mark(2) }}
            observe(part)
            consume(backing)
        }}"
    );
    for rooted in [false, true] {
        let fixture = Fixture::range_receiver_source("ordinary.ko", &text, rooted);
        let (owned, events) = capture(|| fixture.shared());
        assert!(
            owned.clone().validate().is_ok(),
            "{:?} {:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let source_unit = fixture.source(0);
        let eid = |source| UnitExpressionId::new(source_unit, fixture.expression(0, source));
        let observe = eid("observe(part)");
        let consume = eid("consume(backing)");
        let control = eid("if (flag) { mark(1) } else { mark(2) }");
        let types = fixture.typed.types();
        let ast = fixture.parsed[0].ast();
        let Expression::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = ast
            .expressions()
            .get(control.expression())
            .unwrap()
            .payload()
        else {
            panic!("two genuine arms")
        };
        for (arm, expected) in [
            (*then_branch, eid("mark(1)")),
            (*else_branch, eid("mark(2)")),
        ] {
            let Statement::ControlBody { elements } = ast.statements().get(arm).unwrap().payload()
            else {
                panic!("actual braced arm")
            };
            let [call] = elements.as_slice() else {
                panic!("only one evaluation per arm")
            };
            assert!(matches!(
                ast.statements().get(*call).unwrap().payload(),
                Statement::Expression { expression } if *expression == expected.expression()
            ));
            let typed = types.call(expected).expect("typed mark call");
            assert!(!typed.aborts());
            assert!(typed.arguments().iter().all(|arg| !arg.crosses_thread()));
        }
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one real named Range")
        };
        assert_eq!(
            owned
                .closed_range_join_controls()
                .get(&binding.binding())
                .copied(),
            Some(control)
        );
        let [end] = owned.borrow_results().ends() else {
            panic!("one real last use")
        };
        let root = fixture.symbol(0, "backing");
        let loan = binding.source_loan().expect("actual provider source loan");
        assert_eq!(loan.call(), eid("take(backing, 1)"));
        assert_eq!(binding.binding(), fixture.symbol(0, "part"));
        let UnitDropPoint::AfterStatement(point) = end.point() else {
            panic!("last use must not be a lexical or control boundary")
        };
        assert!(matches!(
            ast.statements().get(point.statement()).unwrap().payload(),
            Statement::Expression { expression } if *expression == observe.expression()
        ));
        removal_index(&owned, &events, binding, end);
        let moves: Vec<_> = owned
            .value_deliveries()
            .iter()
            .filter(|delivery| {
                delivery.kind() == UnitValueDeliveryKind::Move
                    && delivery
                        .place()
                        .is_some_and(|place| place.is_root() && place.root() == root)
            })
            .collect();
        let [moved] = moves.as_slice() else {
            panic!("one actual backing move")
        };
        assert_eq!(moved.call(), consume);
        assert!(
            owned
                .drops()
                .iter()
                .all(|fact| fact.target() != UnitDropTarget::Named(root))
        );
        assert!(
            ast.expressions()
                .get(observe.expression())
                .unwrap()
                .span()
                .end()
                < ast
                    .expressions()
                    .get(consume.expression())
                    .unwrap()
                    .span()
                    .start()
        );

        for (label, changed, expected) in [
            (
                "early move",
                text.replace(
                    "observe(part)\n            consume(backing)",
                    "consume(backing)\n            observe(part)",
                ),
                Some("L0135"),
            ),
            (
                "arm writes the original owner",
                text.replace("val backing =", "var backing =")
                    .replace("mark(1)", "backing = listOf(1)"),
                Some("L0135"),
            ),
            (
                "noncontinuing arm with extra evaluation",
                text.replace("mark(1)", "mark(1); return"),
                Some("L0135"),
            ),
            (
                "different moved owner",
                text.replace(
                    "val backing =",
                    "val other = listOf(4)\n            val backing =",
                )
                .replace("consume(backing)", "consume(other)"),
                None,
            ),
        ] {
            assert_ne!(changed, text, "{label}");
            let altered = Fixture::range_receiver_source("ordinary.ko", &changed, rooted);
            let current = altered.shared();
            assert_eq!(
                current
                    .closed_range_join_controls()
                    .get(&altered.symbol(0, "part"))
                    .copied(),
                None,
                "{label}"
            );
            if let Some(expected) = expected {
                assert!(
                    current
                        .diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == expected),
                    "{label}: {:?}",
                    current.diagnostics()
                );
            } else {
                assert!(
                    current.clone().validate().is_ok(),
                    "{label}: {:?}",
                    current.diagnostics()
                );
                let read = altered.expression(0, "observe(part)");
                assert!(current.borrow_results().ends().iter().all(|end| {
                    !matches!(end.point(), UnitDropPoint::AfterStatement(point)
                        if matches!(altered.parsed[0].ast().statements().get(point.statement()).unwrap().payload(),
                            Statement::Expression { expression } if *expression == read))
                }), "wrong root cannot qualify for the narrow last-use proof");
            }
        }
    }
}

#[test]
fn closed_range_join_preflight_visits_each_actual_fact_once() {
    use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};

    let measure = |n| {
        let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
            .strip_prefix("package koven.algorithms\n")
            .unwrap();
        let mut text = format!(
            "{provider}
            fun mark(n: Int): Unit {{}}
            fun observe(window: View<Int>): Unit {{}}
            fun consume(own value: List<Int>): Unit {{}}"
        );
        for i in 0..n {
            use std::fmt::Write;
            let arm = if i % 2 == 0 { "return" } else { "mark(1)" };
            writeln!(
                text,
                "\nfun sample{i}(flag: Boolean): Unit {{
                    val backing = listOf(7)
                    borrow val part = take(backing, 1)
                    if (flag) {{ {arm} }} else {{ mark(2) }}
                    observe(part)
                    consume(backing)
                }}"
            )
            .unwrap();
        }
        let fixture = Fixture::range_receiver_source("scale.ko", &text, true);
        let owned = fixture.shared();
        assert!(owned.clone().validate().is_ok());
        let mut visits = [0; 7];
        let indexed = owned.index_closed_range_join_controls(|table| visits[table] += 1);
        assert_eq!(indexed.len(), n);
        assert_eq!(
            owned
                .borrow_results()
                .closed_range_joins
                .iter()
                .filter(|join| join.terminal.is_some())
                .count(),
            n / 2,
            "the scale fixture must contain real terminal receipts",
        );
        assert_eq!(owned.borrow_results().ends().len(), n + n / 2);
        let terminal_roots = owned
            .borrow_results()
            .closed_range_joins
            .iter()
            .filter_map(|join| join.terminal.map(|jump| (join.root, jump)))
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|drop| matches!(drop.target(), UnitDropTarget::Named(root)
                    if terminal_roots.get(&root).is_some_and(|&jump|
                        drop.point() == UnitDropPoint::ControlTransfer(jump))))
                .count(),
            n / 2,
            "each actual terminal branch contributes its own original root drop",
        );
        assert_eq!(
            visits,
            [
                n,
                owned.drops().len(),
                owned.borrow_results().ends().len(),
                owned.borrow_results().bindings().len(),
                owned.loans().len(),
                owned.value_deliveries().len(),
                n
            ]
        );

        // An ambiguous source-qualified key must not return a receipt even
        // when a duplicate row has exactly the same payload.
        let mut invalid = owned.clone();
        let duplicate = invalid.borrow_results.closed_range_joins[0];
        invalid.borrow_results.closed_range_joins.push(duplicate);
        let ambiguous = invalid.index_closed_range_join_controls(|_| {});
        assert!(!ambiguous.contains_key(&duplicate.binding));
        assert_eq!(ambiguous.len(), n - 1);
        invalid.borrow_results.closed_range_joins.clear();
        assert!(
            invalid
                .index_closed_range_join_controls(|_| panic!("no rows read without candidates"))
                .is_empty(),
        );
        visits
    };
    let small = measure(8);
    let large = measure(16);
    for (small, large) in small.into_iter().zip(large) {
        assert!(large <= 2 * small, "{small} rows grew to {large}");
    }
}

#[test]
fn named_range_loop_reuse_authority_requires_real_provider_and_owner_delivery() {
    use crate::{
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind, UnitLoanTarget, UnitValueDeliveryKind,
        },
        parser::Statement,
    };
    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let src = format!(
        r#"{provider}
fun observe(part: View<Int>): Unit {{
    if (part.size == 1) {{ println("still live") }}
}}
fun consume(own xs: List<Int>): Unit {{
    if (xs.size == 2) {{ println("owner") }}
}}
fun main(): Unit {{
    val xs = listOf(7, 9)
    borrow val part = take(xs, 1)
    for (item in part) {{
        if (item == 7) {{ println("element") }}
    }}
    observe(part)
    consume(xs)
}}
"#
    );
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("range-reuse.ko", &src, rooted);
        let (owned, events) = capture(|| f.shared());
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "rooted={rooted}: {:?} {:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let expr = |s| UnitExpressionId::new(f.source(0), f.expression(0, s));
        let ast = f.parsed[0].ast();
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one actual named descriptor");
        };
        let [end] = owned.borrow_results().ends() else {
            panic!(
                "one actual descriptor end: {:?}",
                owned.borrow_results().ends()
            );
        };
        assert_eq!(binding.binding(), end.binding());
        let source_loan = binding.source_loan().unwrap();
        assert_eq!(source_loan.call(), expr("take(xs, 1)"));
        let UnitLoanTarget::Place(root) = binding.origin() else {
            panic!("original backing root");
        };
        let loop_stmt = ast.statements().iter().find_map(|(id, statement)| {
            matches!(statement.payload(), Statement::For { .. })
                .then_some(UnitStatementId::new(f.source(0), id))
                .filter(|id| owned.iteration(*id).is_some_and(|plan|
                    matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.root() == binding.binding())))
        }).expect("actual named Range provider");
        let plan = owned.iteration(loop_stmt).unwrap();
        let exhaust = plan
            .exits()
            .iter()
            .find(|edge| edge.kind() == UnitIterationExitKind::Exhaustion)
            .expect("real exhaustion");
        assert!(
            exhaust
                .actions()
                .iter()
                .any(|action| matches!(action, Action::FinishProvider(id) if *id == loop_stmt))
        );
        assert!(
            exhaust
                .actions()
                .iter()
                .any(|action| matches!(action, Action::EndSource(id) if *id == loop_stmt))
        );
        assert!(!exhaust.actions().iter().any(|action| match action {
            Action::EndBinding { symbol: ended, .. } => *ended == binding.binding(),
            Action::Drop(dropped) => dropped.target() == UnitDropTarget::Named(root.root()),
            _ => false,
        }));
        let UnitDropPoint::AfterStatement(last) = end.point() else {
            panic!("not lexical/loop exit");
        };
        let observe = expr("observe(part)");
        assert!(
            matches!(ast.statements().get(last.statement()).unwrap().payload(),
            Statement::Expression { expression } if *expression == observe.expression())
        );
        removal_index(&owned, &events, binding, end);
        let consume = expr("consume(xs)");
        let [witness] = owned.borrow_results().named_range_loop_reuses.as_slice() else {
            panic!("exactly one passive, source-qualified candidate");
        };
        assert!(owned.borrow_results().closed_range_joins.is_empty());
        assert_eq!(witness.loop_exit, UnitDropPoint::LoopExit(loop_stmt));
        assert_eq!(
            owned
                .named_range_loop_reuse_controls()
                .get(&binding.binding()),
            Some(&(witness.body_control, None))
        );
        let mut missing_provider = owned.clone();
        missing_provider
            .iterations
            .retain(|plan| plan.descriptor().statement() != loop_stmt);
        assert!(
            missing_provider
                .named_range_loop_reuse_controls()
                .is_empty()
        );
        let mut duplicate = owned.clone();
        duplicate
            .borrow_results
            .named_range_loop_reuses
            .push(*witness);
        assert!(duplicate.named_range_loop_reuse_controls().is_empty());
        assert_eq!(witness.source, plan.descriptor().source());
        assert_eq!(
            witness.body_control,
            expr(r#"if (item == 7) { println("element") }"#)
        );
        assert_eq!(witness.binding, binding.binding());
        assert_eq!(witness.root, root.root());
        assert_eq!(witness.observer, observe);
        assert_eq!(witness.end, end.point());
        assert_eq!(witness.consume, consume);
        let moved = ast
            .expressions()
            .get(witness.consumed_operand.expression())
            .unwrap();
        assert_eq!(f.sources.slice(moved.span()), Ok("xs"));
        assert_ne!(witness.body_control, witness.source);
        assert!(owned.value_deliveries().iter().any(|delivery| {
            delivery.call() == witness.consume
                && delivery.argument() == witness.consumed_operand
                && delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root.root())
                && delivery.kind() == UnitValueDeliveryKind::Move
        }));
        assert!(
            owned
                .value_deliveries()
                .iter()
                .any(|delivery| delivery.call() == consume
                    && delivery.kind() == UnitValueDeliveryKind::Move)
        );
        for blocked in [
            src.replace("    observe(part)", "    observe(part)\n    observe(part)"),
            src.replace(
                "    observe(part)\n    consume(xs)",
                "    consume(xs)\n    observe(part)",
            ),
            src.replace(
                r#"if (item == 7) { println("element") }"#,
                r#"if (item == 7) { println("element") }; println("extra")"#,
            ),
        ] {
            let f = Fixture::range_receiver_source("wrong-range-reuse.ko", &blocked, rooted);
            let rejected = f.shared();
            assert!(rejected.borrow_results().named_range_loop_reuses.is_empty());
            assert!(rejected.named_range_loop_reuse_controls().is_empty());
            assert!(
                rejected
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == "L0135"),
                "{:?}",
                rejected.diagnostics()
            );
        }
    }
}

#[test]
fn named_range_loop_reuse_conditional_break_retires_provider_then_keeps_descriptor_through_observer()
 {
    use crate::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitLoanTarget, UnitValueDeliveryKind,
    };
    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        r#"{provider}
fun observe(part: View<Int>): Unit {{
    if (part.size == 2) {{ println("view") }}
}}
fun consume(own xs: List<Int>): Unit {{
    if (xs.size == 2) {{ println("owner") }}
}}
fun main(): Unit {{
    val xs = listOf(7, 9)
    borrow val part = take(xs, 2)
    for (item in part) {{
        if (item == 7) {{ break }}
    }}
    observe(part)
    consume(xs)
}}
"#
    );
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("named-range-break.ko", &source, rooted);
        let (owned, events) = capture(|| f.shared());
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "rooted={rooted}: {:?} {:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let ids = |spelling| UnitExpressionId::new(f.source(0), f.expression(0, spelling));
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one real Range descriptor: {:?}", owned.diagnostics())
        };
        let UnitLoanTarget::Place(original) = binding.origin() else {
            panic!("original list root")
        };
        let matching = owned.iterations().iter().find(|plan| {
            matches!(plan.source(), Some(UnitLoanTarget::Place(place))
                if place.root() == binding.binding())
        });
        let break_id = ids("break");
        let control = ids("if (item == 7) { break }");
        assert_eq!(
            owned
                .named_range_loop_reuse_controls()
                .get(&binding.binding()),
            Some(&(
                control,
                Some(crate::ownership_checking::NamedRangeLoopTransfer::Break(
                    break_id
                ))
            )),
        );
        let mut missing_break = owned.clone();
        for plan in &mut missing_break.iterations {
            plan.exits
                .retain(|exit| exit.point() != UnitDropPoint::ControlTransfer(break_id));
        }
        assert!(missing_break.named_range_loop_reuse_controls().is_empty());
        let mut unqualified = owned.clone();
        unqualified.borrow_results.named_range_loop_reuses[0].transfer = None;
        assert!(unqualified.named_range_loop_reuse_controls().is_empty());
        let mut wrong_point = owned.clone();
        for plan in &mut wrong_point.iterations {
            for exit in &mut plan.exits {
                if exit.point() == UnitDropPoint::ControlTransfer(break_id) {
                    exit.point = UnitDropPoint::ControlTransfer(control);
                }
            }
        }
        assert!(wrong_point.named_range_loop_reuse_controls().is_empty());
        let mut wrong_owner = owned.clone();
        for plan in &mut wrong_owner.iterations {
            for exit in &mut plan.exits {
                if exit.point() == UnitDropPoint::ControlTransfer(break_id)
                    && let Action::EndBinding { symbol, .. } = &mut exit.actions[0]
                {
                    *symbol = binding.binding();
                }
            }
        }
        assert!(wrong_owner.named_range_loop_reuse_controls().is_empty());
        let plan = matching.expect("actual original-Range iteration");
        let provider = plan.descriptor().statement();
        let exit = plan
            .exits()
            .iter()
            .find(|exit| {
                matches!(exit.kind(), Exit::Break(id)
            if id == break_id)
            })
            .expect("exact explicit break exit");
        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(break_id));
        let [element] = plan.bindings() else {
            panic!("one loop item")
        };
        assert!(matches!(exit.actions(),
            [Action::EndBinding { statement, symbol }, Action::EndElement(end),
             Action::FinishProvider(finish), Action::EndSource(source)]
            if *statement == provider && *symbol == element.symbol()
                && *end == provider && *finish == provider && *source == provider));
        assert!(!exit.actions().iter().any(|action| matches!(action,
            Action::Drop(drop) if drop.target() == UnitDropTarget::Named(original.root()))));
        let exhaustion = plan
            .exits()
            .iter()
            .find(|exit| matches!(exit.kind(), Exit::Exhaustion))
            .expect("separate exhaustion");
        assert_eq!(exhaustion.point(), UnitDropPoint::LoopExit(provider));
        assert!(
            matches!(exhaustion.actions(), [Action::FinishProvider(finish), Action::EndSource(source)]
            if *finish == provider && *source == provider)
        );
        let [end] = owned.borrow_results().ends() else {
            panic!("one descriptor end")
        };
        assert_eq!(end.binding(), binding.binding());
        let UnitDropPoint::AfterStatement(observer) = end.point() else {
            panic!("descriptor must not retire at either loop exit")
        };
        assert!(
            matches!(f.parsed[0].ast().statements().get(observer.statement()).unwrap().payload(),
            crate::parser::Statement::Expression { expression } if *expression == ids("observe(part)").expression())
        );
        assert_eq!(binding.source_loan().unwrap().call(), ids("take(xs, 2)"));
        removal_index(&owned, &events, binding, end);
        let consume = ids("consume(xs)");
        assert!(owned.value_deliveries().iter().any(|delivery| {
            delivery.call() == consume
                && delivery.kind() == UnitValueDeliveryKind::Move
                && delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == original.root())
        }));
        assert!(
            !owned
                .drops()
                .iter()
                .any(|row| row.target() == UnitDropTarget::Named(original.root()))
        );
        for negative in [
            source.replace(
                "    observe(part)\n    consume(xs)",
                "    consume(xs)\n    observe(part)",
            ),
            source.replace(
                "if (item == 7) { break }",
                "if (item == 7) { return }; if (item == 9) { return }",
            ),
            source.replace(
                "if (item == 7) { break }",
                "if (item == 7) { break }; println(\"other\")",
            ),
        ] {
            assert_ne!(negative, source);
            let blocked =
                Fixture::range_receiver_source("blocked-range-break.ko", &negative, rooted)
                    .shared();
            assert!(
                blocked
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == "L0135"),
                "{:?}",
                blocked.diagnostics()
            );
            assert!(blocked.named_range_loop_reuse_controls().is_empty());
        }
    }
}

mod named_range_continue;
mod terminal_range_join;

mod named_range_return;

#[test]
fn range_join_checks_both_real_edges_before_ending_original_source() {
    use crate::ownership_checking::UnitPreflightFacts;

    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        "{provider}
        fun mark(n: Int): Unit {{}}
        fun observe(window: View<Int>): Unit {{}}
        fun consume(own value: List<Int>): Unit {{}}
        fun run(flag: Boolean): Unit {{
            var other = listOf(4)
            var backing = listOf(7, 9)
            borrow val part = take(backing, 1)
            if (flag) {{ consume(other); other = listOf(8, 10, 12) }} else {{ mark(2) }}
            observe(part)
            consume(backing)
        }}"
    );
    let invalid = source.replace("consume(other); other =", "consume(backing); backing =");
    for rooted in [false, true] {
        let test = Fixture::range_receiver_source("ordinary.ko", &source, rooted);
        let owned = test.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let owner = test.symbol(0, "backing");
        let binding = test.symbol(0, "part");
        assert!(owned.closed_range_join_controls().contains_key(&binding));
        let facts = owned.borrow_results();
        assert!(facts.bindings().iter().any(|fact| {
            fact.binding() == binding
                && matches!(fact.origin(), crate::ownership_checking::UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == owner)
        }));
        let test = Fixture::range_receiver_source("ordinary.ko", &invalid, rooted);
        let invalid_owned = test.shared();
        assert!(
            invalid_owned
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0135")
        );
        assert!(
            !invalid_owned
                .closed_range_join_controls()
                .contains_key(&test.symbol(0, "part"))
        );
    }
}

mod named_range_exhaustion;
