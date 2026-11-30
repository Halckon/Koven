use super::with_iteration_unit_evidence;

#[test]
fn lambda_unused_owned_parameters_drop_at_callable_entry() {
    use lang_frontend::ownership_checking::{OwnershipBindingKind, UnitDropPoint, UnitDropTarget};
    for header in ["xs ->", ""] {
        let text = format!(
            "fun run() {{ val f: (own List<Int>) -> Unit = {{ {header} for (_ in listOf(1)) {{}} }} }}"
        );
        with_iteration_unit_evidence(&text, |_, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            let entries = owned
                .drops()
                .iter()
                .filter_map(|fact| match fact.point() {
                    UnitDropPoint::LambdaEntry(lambda) => Some((lambda, fact)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(lambda, entry)] = entries.as_slice() else {
                panic!("one lambda entry drop: {header}");
            };
            assert_eq!(lambda.source_unit(), unit);
            assert!(matches!(
                parsed
                    .ast()
                    .expressions()
                    .get(lambda.expression())
                    .unwrap()
                    .payload(),
                lang_frontend::parser::Expression::Lambda { .. }
            ));
            let UnitDropTarget::Named(parameter) = entry.target() else {
                panic!("real parameter");
            };
            assert_eq!(parameter.source_unit(), unit);
            let binding = owned
                .bindings()
                .iter()
                .find(|binding| binding.symbol() == parameter)
                .expect("checked parameter");
            assert_eq!(binding.kind(), OwnershipBindingKind::Owned);
            // This capture-free lambda uses the callable ABI, not a fabricated environment.
            assert_eq!(owned.captures_of(*lambda).count(), 0);
            assert_eq!(owned.iterations().len(), 1);
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn control_argument_keeps_pending_callee_and_borrowed_argument_capture_loans() {
    for call in [
        "f(if (flag) 0 else 1, take(xs))",
        "invoke(f, if (flag) 0 else 1, take(xs))",
    ] {
        let completed = call.replace("take(xs)", "0") + "\nval consumed = take(xs)";
        for (body, invalid) in [(call, true), (completed.as_str(), false)] {
            let text = format!(
                "fun read(xs: List<Int>) {{}}\nfun take(own xs: List<Int>): Int {{ return 0 }}\nfun invoke(f: (Int, Int) -> Unit, a: Int, b: Int) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{ val f: (Int, Int) -> Unit = {{ a, b -> read(xs) }}\nval result = {body} }}"
            );
            with_iteration_unit_evidence(&text, |sources, _, _, owned| {
                if invalid {
                    let [diagnostic] = owned.diagnostics() else {
                        panic!("{body}: {:?}", owned.diagnostics());
                    };
                    assert_eq!(diagnostic.code().to_string(), "L0135");
                    assert_eq!(sources.slice(diagnostic.primary_span()), Ok("xs"));
                    assert_eq!(diagnostic.primary_span().start(), text.rfind("xs").unwrap());
                    assert!(owned.clone().validate().is_err());
                } else {
                    assert!(
                        owned.diagnostics().is_empty(),
                        "{body}: {:?}",
                        owned.diagnostics()
                    );
                    assert!(owned.clone().validate().is_ok());
                }
            });
        }
    }
}

#[test]
fn captured_owner_and_callee_survive_branch_cleanup_until_call_returns() {
    use lang_frontend::{
        ownership_checking::{
            UnitClosureCaptureSource as ClosureCaptureSource, UnitDropPoint as DropPoint,
            UnitDropTarget as DropTarget,
        },
        type_checking::UnitExpressionId,
    };
    for call in ["f(0)", "f(if (flag) 0 else 1)"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{ for (_ in listOf(0)) {{ val f: (Int) -> Unit = {{ n -> read(xs) }}\nif (flag) {{}} else {{}}\nval used = {call}\nbreak }} }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let source = owned
                .captures()
                .iter()
                .find_map(|capture| match capture.source() {
                    ClosureCaptureSource::Symbol(symbol) => Some(symbol),
                    ClosureCaptureSource::This => None,
                })
                .unwrap();
            let call_id = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == call).then_some(id))
                .unwrap();
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == DropTarget::Named(source))
                .collect::<Vec<_>>();
            // The zero-iteration exhaustion path has its own owner cleanup.
            assert_eq!(drops.len(), 2, "{call}: {drops:?}");
            assert_eq!(
                drops
                    .iter()
                    .filter(|fact| fact.point()
                        == DropPoint::CallReturn(UnitExpressionId::new(unit, call_id)))
                    .count(),
                1,
                "{call}: {drops:?}"
            );
            assert_eq!(
                drops
                    .iter()
                    .filter(|fact| matches!(fact.point(), DropPoint::LoopExit(_)))
                    .count(),
                1,
                "{call}: {drops:?}"
            );
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn pending_callee_scope_cleanup_orders_local_capture_before_its_source() {
    use lang_frontend::{
        ownership_checking::{
            UnitClosureCaptureSource as ClosureCaptureSource, UnitDropPoint as DropPoint,
            UnitDropTarget as DropTarget, UnitIterationCleanupAction as Action,
        },
        type_checking::UnitExpressionId,
    };
    for transfer in ["return", "break", "continue"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flag: Boolean) {{ for (_ in listOf(0)) {{ val xs = listOf(1)\nval f: (Int) -> Unit = {{ n -> read(xs) }}\nval used = f(if (flag) {transfer} else 0) }} }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let [capture] = owned.captures() else {
                panic!("one shared capture");
            };
            let ClosureCaptureSource::Symbol(source) = capture.source() else {
                panic!("the actual local source");
            };
            let exit = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (sources.slice(node.span()).unwrap() == transfer).then_some(id)
                })
                .unwrap();
            let point = DropPoint::ControlTransfer(UnitExpressionId::new(unit, exit));
            let actions = owned
                .iteration_cleanup_at(point)
                .expect("the actual iteration exit");
            let positions = |predicate: &dyn Fn(&Action) -> bool| {
                actions
                    .iter()
                    .enumerate()
                    .filter_map(|(i, action)| predicate(action).then_some(i))
                    .collect::<Vec<_>>()
            };
            let source_drops = positions(
                &|action| matches!(action, Action::Drop(fact) if fact.target() == DropTarget::Named(source)),
            );
            let closure_drops = positions(&|action| {
                matches!(action, Action::Drop(fact) if matches!(fact.target(), DropTarget::Named(symbol) if symbol.source_unit() == unit && symbol != source)
                    && fact.value_origin().start() == text.find("val f").unwrap() + "val ".len()
                    && sources.slice(fact.value_origin()) == Ok("f"))
            });
            let endings = positions(&|action| {
                matches!(action, Action::EndCaptureLoan { closure, source }
                    if *closure == capture.lambda() && *source == capture.source())
            });
            let ([source], [holder], [end]) = (
                source_drops.as_slice(),
                closure_drops.as_slice(),
                endings.as_slice(),
            ) else {
                panic!(
                    "exactly one capture ending and two matching drops on {transfer}: {actions:?}"
                );
            };
            assert!(holder < source && end < source, "{transfer}: {actions:?}");
            assert!(owned.clone().validate().is_ok());
        });
    }
}

// The Unit marker is an input to the environment's drop, not a second runtime
// end of the capture loan. Assert the actual original holders and both edges.
#[test]
fn pending_temporary_capture_ends_between_environment_and_source_drop() {
    use lang_frontend::{
        ownership_checking::{
            UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget,
            UnitIterationCleanupAction as Action, UnitLoanTarget,
        },
        type_checking::UnitExpressionId,
    };
    let text = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(early: Boolean) { for (_ in listOf(0)) { val xs = listOf(1)\nval used = invoke(({ read(xs) }), if (early) return else 0) } }";
    with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let expr = |text| {
            parsed
                .ast()
                .expressions()
                .iter()
                .find(|(_, node)| sources.slice(node.span()) == Ok(text))
                .map(|(id, _)| UnitExpressionId::new(unit, id))
                .unwrap()
        };
        let argument = expr("({ read(xs) })");
        let call = expr("invoke(({ read(xs) }), if (early) return else 0)");
        let early = UnitDropPoint::ControlTransfer(expr("return"));
        let normal = UnitDropPoint::CallReturn(call);
        let [capture] = owned.captures() else {
            panic!("one real capture");
        };
        let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
            panic!("real lexical source");
        };
        assert_eq!(capture.lambda(), expr("{ read(xs) }"));
        assert_eq!(sources.slice(capture.reference_span()), Ok("xs"));

        let target_environment = UnitDropTarget::Temporary(argument);
        let target_source = UnitDropTarget::Named(source);
        for target in [target_environment, target_source] {
            let points = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == target)
                .map(|fact| fact.point())
                .collect::<Vec<_>>();
            assert_eq!(points, [early, normal], "no pre-dispatch drop: {target:?}");
        }
        let actions = owned
            .iteration_cleanup_at(early)
            .expect("early provider exit");
        assert!(matches!(actions.get(..4), Some([
            Action::EndCallLoan(loan),
            Action::EndCaptureLoan { closure, source },
            Action::Drop(environment),
            Action::Drop(backing),
        ]) if loan.call() == call
            && loan.argument() == argument
            && loan.target() == &UnitLoanTarget::Temporary(argument)
            && *closure == capture.lambda()
            && *source == capture.source()
            && environment.target() == target_environment
            && backing.target() == target_source));
        let drops = owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == normal)
            .map(|fact| fact.target())
            .collect::<Vec<_>>();
        assert_eq!(drops, [target_environment, target_source]);
        assert!(owned.clone().validate().is_ok());
    });
}
