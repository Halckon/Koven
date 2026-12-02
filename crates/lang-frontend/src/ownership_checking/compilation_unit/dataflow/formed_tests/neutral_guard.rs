use super::*;

#[test]
fn neutral_guard_needs_the_real_evaluation_and_exact_builtin_operands() {
    let content = format!(
        "{SOURCE}\nfun probe(stop: Boolean): Unit {{
            if (((stop == true))) {{}}
            if (false != (stop)) {{}}
            if (true == true) {{}}
            if (stop == stop) {{}}
            if (!stop) {{}}
            if (readWithSideEffect(stop)) {{}}
        }}
        fun readWithSideEffect(value: Boolean): Boolean {{
            println(\"effect\")
            return value
        }}"
    );
    let fixture = Fixture::new(&[("neutral-guard.ko", &content)]);
    let shared = fixture.shared();
    assert!(
        shared.diagnostics().is_empty(),
        "{:?}",
        shared.diagnostics()
    );
    let parts = fixture.parts(&shared);
    let stop = fixture.symbol(0, "stop");

    with_checker(&fixture, &parts, false, |checker| {
        let guards = checker
            .parsed
            .ast()
            .expressions()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Expression::If { condition, .. } => Some(*condition),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut proven = 0;
        let mut actual_guard = None;
        for guard in guards {
            let span = checker
                .parsed
                .ast()
                .expressions()
                .get(guard)
                .unwrap()
                .span();
            let text = fixture.sources.slice(span).unwrap();
            let candidate = checker.neutral_guard_candidate(guard);
            let expected = matches!(text, "((stop == true))" | "false != (stop)");
            if text == "flag" {
                continue;
            }
            assert_eq!(candidate.is_some(), expected, "{text}");
            let Some(candidate) = candidate else {
                continue;
            };
            proven += 1;
            actual_guard = Some((guard, span));
            assert_eq!(candidate.guard, checker.unit_expression(guard));
            assert_eq!(candidate.selector, stop);
            assert_ne!(candidate.read, candidate.guard);
            let mut state = State::default();
            // Match check_item's actual function entry: even a scalar formal
            // attaches the callable origin arena before the first expression.
            checker.seed_callable_parameter(stop, &mut state);
            let entry = checker.resource_snapshot(&state);
            let diagnostic_count = checker.diagnostics.len();
            let evaluation = checker.evaluate_guard_once(guard, state, true).unwrap();
            assert_eq!(checker.diagnostics.len(), diagnostic_count, "{text}");
            assert_eq!(
                evaluation
                    .flows
                    .next
                    .as_ref()
                    .map(|state| checker.resource_snapshot(state)),
                Some(entry),
                "{text}: comparison must not alter the actual resource snapshot"
            );
            assert!(
                evaluation
                    .exact
                    .is_some_and(|proof| proof.matches(candidate))
            );
        }
        assert_eq!(proven, 2);
        let (guard, span) = actual_guard.unwrap();
        let mut unavailable = State::default();
        checker.seed_callable_parameter(stop, &mut unavailable);
        unavailable.moved.insert(stop, span);
        let diagnostics = checker.diagnostics.len();
        let rejected = checker
            .evaluate_guard_once(guard, unavailable, true)
            .unwrap();
        assert!(
            rejected.exact.is_none(),
            "a real unavailable read cannot confirm custody"
        );
        assert_eq!(
            checker.diagnostics.len(),
            diagnostics + 1,
            "one evaluation emitted one diagnostic"
        );
    });
}

#[test]
fn exact_guard_scope_returns_only_the_single_authored_if_proof() {
    let source = format!(
        "{SOURCE}
fun effect(flag: Boolean): Boolean {{ println(\"effect\"); return flag }}
fun probe(stop: Boolean): Unit {{
    if (stop == true) {{}}
    if (stop != false) {{}}
    if (effect(stop)) {{}}
}}"
    );
    let fixture = Fixture::new(&[("guard-scope.ko", &source)]);
    let shared = fixture.shared();
    assert!(
        shared.diagnostics().is_empty(),
        "{:?}",
        shared.diagnostics()
    );
    let parts = fixture.parts(&shared);
    let stop = fixture.symbol(0, "stop");
    with_checker(&fixture, &parts, false, |checker| {
        let find = |text| {
            let ast = checker.parsed.ast().expressions();
            ast.iter()
                .find_map(|(control, node)| {
                    let Expression::If { condition, .. } = node.payload() else {
                        return None;
                    };
                    (fixture.sources.slice(ast.get(*condition).ok()?.span()) == Ok(text))
                        .then_some((control, *condition))
                })
                .unwrap()
        };
        let (control, guard) = find("stop == true");
        let (other, other_guard) = find("stop != false");
        let (effect, effect_guard) = find("effect(stop)");
        let exact = checker.unit_expression(control);
        let condition = checker.unit_expression(guard);
        let other_exact = checker.unit_expression(other);
        let other_condition = checker.unit_expression(other_guard);
        let effect_exact = checker.unit_expression(effect);
        let effect_condition = checker.unit_expression(effect_guard);
        let evaluate = |checker: &mut Checker<'_>, control| {
            let mut state = State::default();
            checker.seed_callable_parameter(stop, &mut state);
            checker.check_expression(control, state, ExpressionUse::Read)
        };

        // A nested, different If must not overwrite the outer scope's token.
        let (_, proof) = checker
            .with_exact_guard(exact, condition, |checker| {
                evaluate(checker, other)?;
                let (_, inner) =
                    checker.with_exact_guard(other_exact, other_condition, |checker| {
                        evaluate(checker, other)
                    })?;
                assert!(inner.is_some_and(|proof| proof.proves(other_condition)));
                evaluate(checker, control)
            })
            .unwrap();
        assert!(proof.is_some_and(|proof| proof.proves(condition)));
        assert!(checker.exact_guard_scope.is_none());

        let (_, proof) = checker
            .with_exact_guard(exact, condition, |checker| {
                evaluate(checker, control)?;
                evaluate(checker, control)
            })
            .unwrap();
        assert!(
            proof.is_none(),
            "duplicate evaluation invalidates the scope"
        );

        let (_, proof) = checker
            .with_exact_guard(effect_exact, effect_condition, |checker| {
                evaluate(checker, effect)
            })
            .unwrap();
        assert!(
            proof.is_none(),
            "a runtime call is not an exact neutral guard"
        );

        let failed = checker.with_exact_guard(exact, condition, |checker| {
            evaluate(checker, control)?;
            Err::<(), _>(OwnershipCheckingError::InvalidUnitArgumentType {
                source_unit: exact.source_unit().index(),
                expression: control.index(),
            })
        });
        assert!(failed.is_err());
        assert!(
            checker.exact_guard_scope.is_none(),
            "a failed scope retains no token"
        );
    });
}

#[test]
fn rejected_guard_settlement_keeps_no_range_or_iteration_publication() {
    let provider = include_str!("../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        "{provider}
class Holder(var target: Int)
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun observe(item: Int): Unit {{}}
fun run(stop: Boolean): Unit {{
    val xs = listOf(7, 9)
    val n: Int = 2
    for (item in take(id(xs), n)) {{
        if (stop == true) {{ return }}
        observe(item)
    }}
}}"
    );
    let fixture = Fixture::range_receiver_source("range-guard-rejection.ko", &source, false);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    let before = fixture.dataflow(&parts);
    assert!(before.diagnostics.is_empty(), "{:?}", before.diagnostics);
    assert!(
        before
            .borrow_results
            .range_uses()
            .iter()
            .any(
                |row| row.site() == crate::ownership_checking::RangeUseSite::Iteration
                    && row.upstream_source_loan().is_some()
            )
    );
    super::super::neutral_guard::reject_actual_guard_for_test(|| {
        with_checker_phase(&fixture, &parts, false, false, |checker| {
            let rejected = checker
                .diagnostics
                .iter()
                .find(|diag| diag.code().to_string() == "L0164")
                .unwrap();
            assert_eq!(fixture.sources.slice(rejected.primary_span()), Ok("id(xs)"));
            let range = checker
                .parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (fixture.sources.slice(node.span()) == Ok("take(id(xs), n)")).then_some(id)
                })
                .unwrap();
            assert!(checker.range_use(range).is_none());
            assert!(
                !checker
                    .range_use_slots
                    .contains_key(&checker.unit_expression(range))
            );
            assert!(
                !checker
                    .iterations
                    .values()
                    .any(|plan| plan.descriptor().source() == checker.unit_expression(range))
            );
            assert!(
                !checker
                    .loans
                    .iter()
                    .any(|loan| loan.call() == checker.unit_expression(range))
            );
        });
    });
    let rejected =
        super::super::neutral_guard::reject_actual_guard_for_test(|| fixture.dataflow(&parts));
    assert!(!rejected.diagnostics.is_empty());
    assert!(rejected.borrow_results.range_uses().is_empty());
    assert!(rejected.iterations.is_empty());
}

#[test]
fn rejected_member_guard_revokes_receiver_source_and_child_before_planning() {
    let source = r#"
class Holder(var target: Int)
class Reader(val tag: Int) { fun observe(items: List<Int>, own n: Int): Unit {} }
fun id(input: List<Int>): borrow List<Int> from input = input
fun consume(own value: List<Int>): Unit {}
fun accept(reader: Reader, stop: Boolean): Unit {
    val xs = listOf(7, 9)
    reader.observe(id(xs), if (stop == true) { return } else 1)
    consume(xs)
}
"#;
    let fixture = Fixture::new(&[("member-guard-reject.ko", source)]);
    let shared = fixture.shared();
    let parts = fixture.parts(&shared);
    let accepted = fixture.dataflow(&parts);
    assert!(
        accepted.diagnostics.is_empty(),
        "{:?}",
        accepted.diagnostics
    );
    let [early] = accepted.return_borrow_retirements.as_slice() else {
        panic!("one actual early member edge");
    };
    assert!(early.member_guard().is_some());
    assert!(early.member_receiver().is_some());
    let [child, upstream] = early.ended_loans();
    let call = child.call();
    let operand = child.argument();
    let producer = upstream.call();

    super::super::neutral_guard::reject_actual_guard_for_test(|| {
        with_checker_phase(&fixture, &parts, false, false, |checker| {
            let rejected = checker
                .diagnostics
                .iter()
                .find(|diag| diag.code().to_string() == "L0164")
                .unwrap();
            assert_eq!(fixture.sources.slice(rejected.primary_span()), Ok("id(xs)"));
            assert!(checker.receiver_facts.iter().all(|r| r.call() != call));
            assert!(
                checker
                    .loans
                    .iter()
                    .all(|r| r.call() != call && r.call() != producer)
            );
            assert!(
                checker
                    .borrow_results
                    .call_uses()
                    .iter()
                    .all(|r| r.call() != call)
            );
            assert!(
                !checker
                    .normal_member_receivers
                    .contains_key(&(call, operand))
            );
            assert!(
                !checker
                    .return_borrow_candidates
                    .contains_key(&(call, operand))
            );
            assert!(!checker.member_return_guards.contains_key(&(call, operand)));
            assert!(!checker.entered_calls.contains(&call));
            assert!(!checker.entered_calls.contains(&producer));
            assert!(!checker.call_dispatch.contains_key(&call));
            assert!(!checker.call_dispatch.contains_key(&producer));
            assert!(!checker.completed_arguments.contains(&operand));
        });
    });
    let denied =
        super::super::neutral_guard::reject_actual_guard_for_test(|| fixture.dataflow(&parts));
    assert!(!denied.diagnostics.is_empty());
    assert!(denied.return_borrow_retirements.is_empty());
    assert!(denied.borrow_call_transports.is_empty());
}
