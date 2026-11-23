use super::*;

#[test]
fn call_entry_transports_owned_opaque_function_without_guessing_a_lambda() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};
    for own in ["own ", ""] {
        let (sources, parsed, owned) = checked(&format!(
            "fun run({own}cb: move () -> Unit) {{ val used = cb() }}"
        ));
        assert!(owned.diagnostics().is_empty());
        assert!(owned.deferred().is_empty());
        let call = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| (sources.slice(node.span()) == Ok("cb()")).then_some(id))
            .unwrap();
        let passes = owned
            .cleanup_steps()
            .iter()
            .filter_map(|(point, action)| match action {
                IterationCleanupAction::PassClosureEnvironment { callee, closure }
                    if *point == DropPoint::CallEntry(call) =>
                {
                    Some((*callee, *closure))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if own.is_empty() {
            assert!(
                passes.is_empty(),
                "borrowed parameters have no callee-owned value slot"
            );
        } else {
            let [(callee, closure)] = passes.as_slice() else {
                panic!("one owned callee environment");
            };
            assert!(
                closure.is_none(),
                "an opaque function is not a known file lambda"
            );
            assert!(
                owned
                    .drops()
                    .iter()
                    .any(|fact| fact.owner() == Some(*callee)
                        && fact.point() == DropPoint::CallReturn(call))
            );
        }
    }
}

#[test]
fn call_entry_does_not_publish_mutable_callee_environment_without_retention() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};

    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {\nvar f: (Int) -> Unit = { n -> read(xs) }\nval used = f(1) }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()) == Ok("f(1)")).then_some(id))
        .unwrap();
    assert!(!owned.cleanup_steps().iter().any(|(point, action)| {
        *point == DropPoint::CallEntry(call)
            && matches!(
                action,
                IterationCleanupAction::PassClosureEnvironment { .. }
            )
    }));
}

#[test]
fn call_entry_does_not_reuse_callee_owner_consumed_by_argument() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};

    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun run(own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nval used = f(consume(f)) }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()) == Ok("f(consume(f))")).then_some(id))
        .unwrap();
    assert!(!owned.cleanup_steps().iter().any(|(point, action)| {
        *point == DropPoint::CallEntry(call)
            && matches!(
                action,
                IterationCleanupAction::PassClosureEnvironment { .. }
            )
    }));
}

#[test]
fn call_entry_does_not_treat_conditional_callee_consumption_as_unconditional() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};

    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun noop(): Unit {}\nfun run(flag: Boolean, own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nval used = f(if (flag) (consume(f)) else (noop())) }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            (sources.slice(node.span()) == Ok("f(if (flag) (consume(f)) else (noop()))"))
                .then_some(id)
        })
        .unwrap();
    assert!(!owned.cleanup_steps().iter().any(|(point, action)| {
        *point == DropPoint::CallEntry(call)
            && matches!(
                action,
                IterationCleanupAction::PassClosureEnvironment { .. }
            )
    }));
}

#[test]
fn pending_conditional_closure_keeps_sources_until_call_or_argument_transfer() {
    use lang_frontend::ownership_checking::{ClosureCaptureSource, DropPoint, DropTarget};
    for template in [
        "(if (flag) first else second)(if (early) return else 0)",
        "invoke(if (flag) ({ read(xs) }) else ({ read(ys) }), if (early) return else 0)",
    ] {
        for argument in ["if (early) return else 0", "if (early) 1 else 0"] {
            let call = template.replace("if (early) return else 0", argument);
            let declarations = if call.starts_with("(if") {
                "val first: (Int) -> Unit = { n -> read(xs) }\nval second: (Int) -> Unit = { n -> read(ys) }\n"
            } else {
                ""
            };
            let (sources, parsed, owned) = checked(&format!(
                "fun read(xs: List<Int>) {{}}\nfun invoke(f: () -> Unit, n: Int) {{ val used = f() }}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) {{ {declarations}val used = {call} }}"
            ));
            assert!(
                owned.diagnostics().is_empty(),
                "{call}: {:?}",
                owned.diagnostics()
            );
            let expression = |text: &str| {
                parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find_map(|(id, node)| {
                        (sources.slice(node.span()).unwrap() == text).then_some(id)
                    })
                    .unwrap()
            };
            for capture in owned.captures() {
                let ClosureCaptureSource::Symbol(symbol) = capture.source() else {
                    continue;
                };
                let mut points = vec![DropPoint::CallReturn(expression(&call))];
                if argument.contains("return") {
                    points.push(DropPoint::ControlTransfer(expression("return")));
                }
                for point in points {
                    let drops = owned
                        .drops()
                        .iter()
                        .filter(|fact| fact.point() == point)
                        .collect::<Vec<_>>();
                    let source = drops
                        .iter()
                        .position(|fact| fact.target() == DropTarget::Named(symbol))
                        .expect("selected source must survive to call completion or transfer");
                    assert!(
                        drops[source].condition().is_some(),
                        "only the selected capture remains at {point:?}"
                    );
                    assert!(
                        drops[..source]
                            .iter()
                            .any(|fact| matches!(fact.target(), DropTarget::Temporary(_))),
                        "temporary closure must drop before its captured source: {drops:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn pending_owned_closure_drops_slots_only_before_value_delivery() {
    use lang_frontend::ownership_checking::{DropPoint, DropTarget};
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun invoke(own f: move () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) (move { read(xs) }) else (move { read(ys) }), if (early) return else 0) }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let transfer = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "return").then_some(id))
        .unwrap();
    let slots = owned
        .drops()
        .iter()
        .filter(|fact| matches!(fact.target(), DropTarget::Captured { .. }))
        .collect::<Vec<_>>();
    assert_eq!(
        slots.len(),
        2,
        "callee owns slots after successful delivery: {slots:?}"
    );
    for slot in slots {
        assert_eq!(slot.point(), DropPoint::ControlTransfer(transfer));
        assert!(
            slot.condition().is_some(),
            "only the selected environment has this slot"
        );
        let at_exit = owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == slot.point())
            .collect::<Vec<_>>();
        let slot_index = at_exit.iter().position(|fact| *fact == slot).unwrap();
        assert!(
            at_exit[slot_index + 1..]
                .iter()
                .any(|fact| matches!(fact.target(), DropTarget::Temporary(_))),
            "environment must outlive its slots"
        );
    }
}

#[test]
fn pending_temporary_capture_loan_end_names_its_created_environment() {
    use lang_frontend::ownership_checking::{CleanupOwnerValue, IterationCleanupAction as Action};
    let (_, _, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val used = (if (flag) ({ read(xs) }) else ({ read(ys) }))() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let mut count = 0;
    for (_, action) in owned.cleanup_steps() {
        if let Action::EndCaptureLoan { owner, closure, .. } = action {
            assert!(
                matches!(owned.cleanup_conditions().owner_value(*owner), Some(CleanupOwnerValue::Closure { expression, .. }) if expression == closure)
            );
            assert!(owned.cleanup_steps().iter().any(|(_, action)| matches!(action, Action::CreateClosureOwner { owner: created, closure: expression } if created == owner && expression == closure)));
            count += 1;
        }
    }
    assert_eq!(count, 2);
}
