//! Real assignment failure must not retain a consumer of a rolled-back source loan.
use super::*;

fn source(mutable: bool) -> String {
    let binding = if mutable { "var" } else { "val" };
    format!(
        "class Holder(var target:Int)\nfun count(value:View<String>):Int=1\nfun run(source:List<String>):Unit {{count(rangeView(source,0,1));{binding} fixed=0;fixed=count(rangeView(source,0,1))}}"
    )
}

fn assert_source_loans_present(checker: &Checker<'_>) {
    for usage in checker.borrow_results.range_uses() {
        let source = usage.source_loan();
        assert!(
            checker.loans.iter().any(|loan| {
                loan.call() == source.call()
                    && loan.argument() == source.argument()
                    && loan.kind() == crate::ownership_checking::LoanKind::Shared
                    && loan.target() == usage.origin()
            }),
            "every retained consumer must still reference its original source loan"
        );
    }
}

#[test]
fn rejected_assignment_keeps_prefix_and_revokes_rhs_range_use() {
    let text = source(false);
    let fixture = Fixture::range_source(&[("rollback.ko", &text)], 0);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    with_checker_phase(&fixture, &parts, false, false, |checker| {
        assert_eq!(checker.diagnostics.len(), 1);
        assert_eq!(checker.diagnostics[0].code().to_string(), "L0134");
        let diagnostic = &checker.diagnostics[0];
        let target = fixture.symbol(0, "fixed");
        let span = diagnostic.primary_span();
        assert_eq!(fixture.sources.slice(span).unwrap(), "fixed");
        assert_eq!(span.start(), text.rfind("fixed=").unwrap());
        let mut expected = crate::diagnostic::Diagnostic::new(
            &fixture.sources,
            crate::diagnostic::Severity::Error,
            checker.codes.immutable_inout,
            "assignment target is not a mutable place",
            span,
        )
        .unwrap();
        expected
            .add_label(
                &fixture.sources,
                checker.symbol_span(target).unwrap(),
                "immutable binding declared here",
            )
            .unwrap();
        assert_eq!(*diagnostic, expected);
        let uses = checker.borrow_results.range_uses();
        assert_eq!(uses.len(), 1, "only the real pre-assignment use survives");
        let call_span = checker
            .parsed
            .ast()
            .expressions()
            .get(uses[0].expression().expression())
            .unwrap()
            .span();
        assert_eq!(
            fixture.sources.slice(call_span).unwrap(),
            "rangeView(source,0,1)"
        );
        assert!(call_span.start() < checker.diagnostics[0].primary_span().start());
        let rolled_back = checker
            .parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                let span = node.span();
                (span.start() > call_span.start()
                    && fixture.sources.slice(span) == Ok("rangeView(source,0,1)"))
                .then_some(id)
            })
            .expect("the distinct RHS Range expression");
        assert_eq!(
            checker.range_use(uses[0].expression().expression()),
            Some(&uses[0]),
        );
        assert!(
            !checker
                .range_use_slots
                .contains_key(&checker.unit_expression(rolled_back))
        );
        assert!(checker.range_use(rolled_back).is_none());
        assert_source_loans_present(checker);
    });
    // The existing aggregate failure gate already revokes public/raw products.
    let raw = fixture.dataflow(&parts);
    assert!(!raw.diagnostics.is_empty());
    assert!(raw.borrow_results.range_uses().is_empty());
}

#[test]
fn successful_assignment_keeps_both_range_uses_and_sources() {
    let text = source(true);
    let fixture = Fixture::range_source(&[("accepted.ko", &text)], 0);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    with_checker_phase(&fixture, &parts, false, false, |checker| {
        assert!(checker.diagnostics.is_empty());
        let uses = checker.borrow_results.range_uses();
        assert_eq!(uses.len(), 2);
        assert_ne!(uses[0].expression(), uses[1].expression());
        for usage in uses {
            assert_eq!(
                checker.range_use(usage.expression().expression()),
                Some(usage),
            );
        }
        assert_source_loans_present(checker);
    });
    let raw = fixture.dataflow(&parts);
    assert!(raw.diagnostics.is_empty());
    assert!(raw.deferred.is_empty());
    assert_eq!(raw.borrow_results.range_uses().len(), 2);
}

#[test]
fn range_use_requires_a_source_loan_from_the_current_evaluation() {
    let text = source(true);
    let fixture = Fixture::range_source(&[("current_range.ko", &text)], 0);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    with_checker_phase(&fixture, &parts, false, false, |checker| {
        let [prior, _] = checker.borrow_results.range_uses() else {
            panic!("genuine earlier Range uses");
        };
        let prior = prior.clone();
        let start_without_new_loans = checker.loans.len();
        assert!(
            checker
                .record_range_use(
                    prior.expression().expression(),
                    prior.site(),
                    start_without_new_loans,
                )
                .is_none()
        );
        assert_eq!(checker.borrow_results.range_uses().len(), 2);
        assert_eq!(
            checker.range_use(prior.expression().expression()),
            Some(&prior),
            "no new witness, but the previous valid use remains queryable"
        );
    });
}

#[test]
fn staged_iteration_requires_its_own_real_guard_before_publishing_either_row() {
    let source = r#"
class Holder(var target: Int)
fun observe(item: Int): Unit {}
fun effect(flag: Boolean): Boolean { println("effect"); return flag }
fun run(stop: Boolean, xs: List<Int>): Unit {
    if (stop != false) {}
    for (item in rangeView(xs, 0, 1)) {
        if (stop == true) { return }
        observe(item)
    }
    if (effect(stop)) {}
}
"#;
    let fixture = Fixture::range_source(&[("range-guard-stage.ko", source)], 0);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    with_checker_phase(&fixture, &parts, false, false, |checker| {
        assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
        assert_eq!(checker.iterations.len(), 1);
        let plan = checker.iterations.values().next().unwrap().clone();
        let statement = plan.descriptor().statement();
        let carrier = plan.descriptor().source();
        let row = checker.range_use(carrier.expression()).unwrap().clone();
        let index = checker.borrow_results.range_uses().len() - 1;
        checker.rollback_range_uses(index);
        checker.iterations.remove(&statement);

        let find = |source| {
            checker
                .parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (fixture.sources.slice(node.span()) == Ok(source)).then_some(id)
                })
                .unwrap()
        };
        let guard = find("stop == true");
        let unrelated = find("stop != false");
        let effect = find("effect(stop)");
        let guard_id = checker.unit_expression(guard);
        let staged = || super::super::iteration::StagedRangeIteration {
            range: row.clone(),
            plan: plan.clone(),
            required_guard: Some(guard_id),
        };
        let stop = fixture.symbol(0, "stop");
        let evaluate = |checker: &mut Checker<'_>, id| {
            let mut state = State::default();
            checker.seed_callable_parameter(stop, &mut state);
            checker.evaluate_guard_once(id, state, true).unwrap()
        };

        let wrong = evaluate(checker, unrelated);
        assert!(wrong.exact.is_some());
        let effect = evaluate(checker, effect);
        assert!(effect.exact.is_none());
        for proof in [None, wrong.exact, effect.exact] {
            assert!(!staged().publish(checker, proof));
            assert!(checker.range_use(carrier.expression()).is_none());
            assert_eq!(checker.borrow_results.range_uses().len(), index);
            assert!(!checker.iterations.contains_key(&statement));
        }
        let verified = evaluate(checker, guard);
        assert!(staged().publish(checker, verified.exact));
        assert_eq!(checker.range_use(carrier.expression()), Some(&row));
        assert_eq!(checker.iterations.get(&statement), Some(&plan));
    });
}

#[test]
fn actual_same_backing_pair_stages_both_ranges_before_any_index_publication() {
    for guard in ["stop", "stop == true"] {
        check_actual_same_backing_pair_staging(guard);
    }
}

fn check_actual_same_backing_pair_staging(authored_guard: &str) {
    use super::super::range_construction::StagedSameBackingPair;
    use crate::ownership_checking::RangeUseSite;

    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko");
    let text = format!(
        "package app
import koven.algorithms.take
import koven.algorithms.drop
class Holder(var target: Int)
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {{}}
fun consume(own xs: List<Int>): Unit {{}}
fun probe(foreign_guard_parameter: Boolean): Unit {{ if (foreign_guard_parameter) {{}} }}
fun run(stop: Boolean): Unit {{
    val xs = listOf(7, 9)
    val n: Int = 1
    paired(take(id(xs), n), drop(id(xs), n), if ({authored_guard}) {{ return }} else 1)
    consume(xs)
}}"
    );
    let fixture = Fixture::paired_range_sources(&text, provider);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    let checked = fixture.dataflow(&parts);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    assert_eq!(checked.same_backing_ranges.len(), 1);
    assert_eq!(
        checked.same_backing_ranges[0].guard().is_some(),
        authored_guard != "stop"
    );
    // Use the real root traversal to initialize and activate the same-backing
    // journal before inspecting the original checker rows.
    with_checker(&fixture, &parts, false, |checker| {
        let [a, b] = checker.borrow_results.range_uses() else {
            panic!("two actual same-backing Range uses");
        };
        let members = [a.clone(), b.clone()];
        let [first, second] = members.each_ref().map(|row| row.expression());
        let RangeUseSite::Call(outer) = a.site() else {
            panic!("actual outer call");
        };
        let (control, guard, wrong) = {
            let ast = checker.parsed.ast().expressions();
            let Expression::Call { arguments, .. } = ast.get(outer.expression()).unwrap().payload()
            else {
                panic!("actual call");
            };
            let control = arguments[2].value;
            let Expression::If { condition, .. } = ast.get(control).unwrap().payload() else {
                panic!("actual later If");
            };
            let wrong = ast
                .iter()
                .find_map(|(id, node)| {
                    (fixture.sources.slice(node.span()) == Ok("foreign_guard_parameter"))
                        .then_some(id)
                })
                .unwrap();
            (
                checker.unit_expression(control),
                checker.unit_expression(*condition),
                wrong,
            )
        };
        let prove = |checker: &mut Checker<'_>, symbol, id| {
            let mut state = State::default();
            checker.seed_callable_parameter(symbol, &mut state);
            checker
                .evaluate_guard_once(id, state, true)
                .unwrap()
                .exact
                .unwrap()
        };
        let stop = fixture.symbol(0, "stop");
        let other = fixture.symbol(0, "foreign_guard_parameter");
        let stage = |members| StagedSameBackingPair {
            outer,
            control,
            guard,
            members,
        };
        checker.rollback_range_uses(0);
        let wrong_proof = prove(checker, other, wrong);
        assert!(!stage(members.clone()).publish(checker, wrong_proof));
        let duplicate_proof = prove(checker, stop, guard.expression());
        assert!(!stage([members[0].clone(), members[0].clone()]).publish(checker, duplicate_proof));
        assert!(checker.range_use_slots.is_empty());
        assert!(checker.borrow_results.range_uses().is_empty());

        // A conflict on the second operand must not publish the first or
        // replace the existing second operand's indexed identity.
        checker.publish_range_use(members[1].clone());
        let occupied_proof = prove(checker, stop, guard.expression());
        assert!(!stage(members.clone()).publish(checker, occupied_proof));
        assert!(checker.range_use(first.expression()).is_none());
        assert_eq!(checker.range_use(second.expression()), Some(&members[1]));
        assert_eq!(checker.borrow_results.range_uses(), &members[1..]);
        checker.rollback_range_uses(0);

        let proof = prove(checker, stop, guard.expression());
        assert!(stage(members.clone()).publish(checker, proof));
        assert_eq!(checker.borrow_results.range_uses(), &members);
        assert_eq!(checker.range_use(first.expression()), Some(&members[0]));
        assert_eq!(checker.range_use(second.expression()), Some(&members[1]));
    });
    // Fault injection is consumed only by the real checked If and runs
    // through production pair settlement, not the row helper above.
    super::super::neutral_guard::reject_actual_guard_for_test(|| {
        with_checker(&fixture, &parts, false, |checker| {
            let failure = checker
                .diagnostics
                .iter()
                .find(|d| d.code().to_string() == "L0164")
                .unwrap();
            assert_eq!(fixture.sources.slice(failure.primary_span()), Ok("id(xs)"));
            assert!(checker.borrow_results.range_uses().is_empty());
            assert!(checker.range_use_slots.is_empty());
            assert!(checker.same_backing_ranges.is_empty());
            assert!(checker.paired_guard_receipts.is_empty());
            assert!(checker.borrow_results.call_uses().is_empty());
            for (id, node) in checker.parsed.ast().expressions().iter() {
                if ["take(id(xs), n)", "drop(id(xs), n)", "id(xs)"]
                    .contains(&fixture.sources.slice(node.span()).unwrap())
                {
                    let id = checker.unit_expression(id);
                    assert!(!checker.entered_calls.contains(&id));
                    assert!(!checker.call_dispatch.contains_key(&id));
                    assert!(checker.loans.iter().all(|loan| loan.call() != id));
                }
            }
        });
    });
    let rejected =
        super::super::neutral_guard::reject_actual_guard_for_test(|| fixture.dataflow(&parts));
    assert!(!rejected.diagnostics.is_empty());
    assert!(rejected.same_backing_ranges.is_empty());
    assert!(rejected.paired_range_retirements.is_empty());
    assert!(rejected.borrow_results.range_uses().is_empty());
}

#[test]
fn rejected_mixed_guard_withholds_both_rows_and_only_its_dispatch() {
    for guard in ["stop", "stop == true"] {
        check_mixed_guard_rollback(guard, false);
    }
}

#[test]
fn rejected_distinct_mixed_guard_withholds_both_rows_and_only_its_dispatch() {
    check_mixed_guard_rollback("stop", true);
}

fn check_mixed_guard_rollback(guard: &str, distinct: bool) {
    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko");
    let app = r#"package app
import koven.algorithms.take
class Holder(var target: Int)
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: List<Int>, b: View<Int>, own flag: Int): Unit {}
fun consume(own xs: List<Int>): Unit {}
fun unaffected(): Unit { consume(listOf(4, 5)) }
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val n: Int = 1
    paired(id(xs), take(id(xs), n), if (stop) { return } else 1)
    consume(xs)
}"#
    .replace("if (stop)", &format!("if ({guard})"));
    let app = if distinct {
        app.replace("    val n:", "    val ys = listOf(17, 19, 23)\n    val n:")
            .replace("take(id(xs), n)", "take(id(ys), n)")
            .replace("    consume(xs)\n}", "    consume(xs)\n    consume(ys)\n}")
    } else {
        app
    };
    let fixture = Fixture::paired_range_sources(&app, provider);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    let accepted = fixture.dataflow(&parts);
    assert!(
        accepted.diagnostics.is_empty(),
        "{:?}",
        accepted.diagnostics
    );
    if distinct {
        assert!(accepted.same_backing_ranges.is_empty());
        let [retired] = accepted.paired_range_retirements.as_slice() else {
            panic!("one actual distinct backing retirement");
        };
        assert!(retired.is_mixed());
        assert_ne!(
            retired.children()[0].target(),
            retired.children()[1].target()
        );
    } else {
        assert_eq!(accepted.same_backing_ranges.len(), 1);
        assert_eq!(
            accepted.same_backing_ranges[0].guard().is_some(),
            guard != "stop"
        );
    }
    super::super::neutral_guard::reject_actual_guard_for_test(|| {
        with_checker(&fixture, &parts, false, |checker| {
            let failure = checker
                .diagnostics
                .iter()
                .find(|diag| diag.code().to_string() == "L0164")
                .unwrap();
            assert_eq!(fixture.sources.slice(failure.primary_span()), Ok("id(xs)"));
            assert!(checker.borrow_results.call_uses().is_empty());
            assert!(checker.borrow_results.range_uses().is_empty());
            assert!(checker.return_borrow_candidates.is_empty());
            assert!(checker.range_use_slots.is_empty());
            assert!(checker.mixed_single_backing_sites.is_empty());
            assert!(checker.mixed_range_returns.is_empty());
            assert!(checker.same_backing_ranges.is_empty());
            assert!(checker.paired_guard_receipts.is_empty());
            for (id, node) in checker.parsed.ast().expressions().iter() {
                let authored = fixture.sources.slice(node.span()).unwrap();
                let id = checker.unit_expression(id);
                if authored.starts_with("paired(id(xs),")
                    || matches!(
                        authored,
                        "id(xs)" | "id(ys)" | "take(id(xs), n)" | "take(id(ys), n)"
                    )
                {
                    assert!(!checker.entered_calls.contains(&id));
                    assert!(!checker.call_dispatch.contains_key(&id));
                    assert!(checker.loans.iter().all(|loan| loan.call() != id));
                } else if authored == "consume(listOf(4, 5))" {
                    assert!(checker.entered_calls.contains(&id));
                    assert_eq!(checker.call_dispatch.get(&id), Some(&true));
                }
            }
        });
    });
    let rejected =
        super::super::neutral_guard::reject_actual_guard_for_test(|| fixture.dataflow(&parts));
    assert!(!rejected.diagnostics.is_empty());
    assert!(rejected.same_backing_ranges.is_empty());
    assert!(rejected.paired_range_retirements.is_empty());
    assert!(rejected.borrow_results.call_uses().is_empty());
    assert!(rejected.borrow_results.range_uses().is_empty());
}

#[test]
fn rejected_completed_two_operand_custody_clears_exact_nested_dispatch() {
    use super::super::inline_range_custody::conditional_custody_tracker::reject_completed_for_test;
    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko");
    let app = r#"package app
import koven.algorithms.take
class Holder(var target: Int)
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: List<Int>, b: View<Int>): Unit {}
fun consume(own xs: List<Int>): Unit {}
fun unaffected(): Unit { consume(listOf(4, 5)) }
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(17, 19, 23)
    val n: Int = 1
    paired(id(xs), if (stop) { return } else take(id(ys), n))
    consume(xs)
    consume(ys)
}"#;
    let fixture = Fixture::paired_range_sources(app, provider);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    let accepted = fixture.dataflow(&parts);
    assert!(
        accepted.diagnostics.is_empty(),
        "{:?}",
        accepted.diagnostics
    );
    assert_eq!(accepted.borrow_results.range_uses().len(), 1);
    assert_eq!(accepted.borrow_results.call_uses().len(), 1);
    reject_completed_for_test(|| {
        with_checker_phase(&fixture, &parts, false, false, |checker| {
            let ast = checker.parsed.ast().expressions();
            let actual = |spelling| {
                let mut matches = ast
                    .iter()
                    .filter(|(_, node)| fixture.sources.slice(node.span()) == Ok(spelling));
                let (id, _) = matches.next().expect("actual expression");
                assert!(matches.next().is_none());
                checker.unit_expression(id)
            };
            let outer_text = "paired(id(xs), if (stop) { return } else take(id(ys), n))";
            let outer = actual(outer_text);
            let rejected = checker
                .diagnostics
                .iter()
                .find(|d| d.code().to_string() == "L0164")
                .expect("real transaction rejection");
            assert_eq!(
                fixture.sources.slice(rejected.primary_span()),
                Ok(outer_text)
            );
            assert!(checker.borrow_results.range_uses().is_empty());
            assert!(checker.borrow_results.call_uses().is_empty());
            assert!(checker.range_use_slots.is_empty());
            for call in [
                outer,
                actual("id(xs)"),
                actual("id(ys)"),
                actual("take(id(ys), n)"),
            ] {
                assert!(!checker.entered_calls.contains(&call));
                assert!(!checker.call_dispatch.contains_key(&call));
                assert!(checker.loans.iter().all(|loan| loan.call() != call));
                let Expression::Call { arguments, .. } =
                    ast.get(call.expression()).unwrap().payload()
                else {
                    panic!("actual transaction call");
                };
                for argument in arguments {
                    assert!(
                        !checker
                            .completed_arguments
                            .contains(&checker.unit_expression(argument.value))
                    );
                }
            }
            let unrelated = actual("consume(listOf(4, 5))");
            assert!(checker.entered_calls.contains(&unrelated));
            assert_eq!(checker.call_dispatch.get(&unrelated), Some(&true));
        });
    });
}
