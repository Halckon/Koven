//! A source nomination is not authorization to forward physical backing.
use super::*;
use lang_frontend::{name_resolution::DeclarationId, type_checking::UnitCallTarget};

mod ingress;
pub(super) use ingress::IngressIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Forward {
    pub(in crate::ssa) actual: UnitExpressionId,
    pub(in crate::ssa) target: DeclarationId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::unit_plan) struct Nomination {
    pub(in crate::ssa::unit_plan) ingress: Delivery,
    pub(in crate::ssa::unit_plan) ingress_parameter_span: Span,
    pub(in crate::ssa::unit_plan) actual: UnitExpressionId,
    pub(in crate::ssa::unit_plan) forward: UnitExpressionId,
    pub(in crate::ssa::unit_plan) terminal: DeclarationId,
    pub(in crate::ssa::unit_plan) terminal_worker: Worker,
}

pub(in crate::ssa::unit_plan) fn nominate<'a>(
    proof: &CheckedSource<'_>,
    ingress: &UnitCallDescriptor,
    relay: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    sources: &[&ParsedFile],
    mut terminal_template: impl FnMut(
        DeclarationId,
    ) -> Option<(&'a UnitFunctionTemplate, &'a ParsedFile)>,
) -> Option<Nomination> {
    let typed = proof.typed;
    let owned = proof.owned;
    let UnitCallableTarget::Declaration(relay_name) = relay.target else {
        return None;
    };
    let signature = unit_callable_signature(typed, relay.target)?;
    let [parameter] = signature.parameters() else {
        return None;
    };
    let formal = parameter.symbol()?;
    if formal.source_unit() != relay.source_unit
        || parameter.mode() != ParameterMode::Value
        || !unique_ingress(proof, names, sources, relay_name, ingress.expression())
    {
        return None;
    }
    let ast = parsed.ast();
    let Item::Function { form, .. } = ast.items().get(relay.item).ok()?.payload() else {
        return None;
    };
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload() else {
        return None;
    };
    let Expression::Call {
        callee, arguments, ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [operand] = arguments.as_slice() else {
        return None;
    };
    if operand.mode_marker.is_some()
        || operand.named_prefix.is_some()
        || !matches!(
            ast.expressions().get(operand.value).ok()?.payload(),
            Expression::Name
        )
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let forward = UnitExpressionId::new(relay.source_unit, *expression);
    let actual = UnitExpressionId::new(relay.source_unit, operand.value);
    let descriptor = typed.call(forward)?;
    let UnitCallTarget::Declaration(terminal) = descriptor.target() else {
        return None;
    };
    if terminal == relay_name || !unique_ingress(proof, names, sources, terminal, forward) {
        return None;
    }
    let (target, parsed) = terminal_template(terminal)?;
    let terminal_worker = worker(target, parsed, typed, owned, proof.evidence, names)?;
    let [mapping] = descriptor.arguments() else {
        return None;
    };
    if terminal_worker.owners() != 1
        || terminal_worker.invariant_provider.is_some()
        || descriptor.receiver().is_some()
        || descriptor.borrow_return().is_some()
        || descriptor.aborts()
        || !descriptor.instance().type_arguments().is_empty()
        || !is_unit(typed, descriptor.return_type())
        || (
            mapping.argument_index(),
            mapping.parameter_index(),
            mapping.mode(),
        ) != (0, 0, ParameterMode::Value)
        || mapping.crosses_thread()
        || mapping.parameter_type() != parameter.ty()
        || typed.symbol_type(terminal_worker.formal) != Some(parameter.ty())
        || typed.expression_type(actual) != Some(parameter.ty())
        || typed.expression_falls_through(actual) != Some(true)
        || !owned.call_argument_completed(actual)
        || !matches!(proof.evidence.source.callable_origin(owned, actual).map(|fact| fact.origin()),
            Some(UnitCallableOrigin::Parameter(symbol)) if symbol == formal)
        || proof
            .evidence
            .named_rows(owned.drops())
            .contains_key(&formal)
    {
        return None;
    }
    let movement = proof
        .evidence
        .unique_move(owned.value_deliveries(), (forward, actual))?;
    if movement.kind() != UnitValueDeliveryKind::Move
        || movement.parameter_span() != Some(terminal_worker.parameter_span)
        || !movement
            .place()
            .is_some_and(|place| place.is_root() && place.root() == formal)
    {
        return None;
    }
    // Sole positional ingress description; never published as a terminal worker.
    let ingress_slot = Worker {
        formal,
        invoke: forward,
        parameter_span: parameter.span(),
        invariant_provider: None,
        second: None,
        locals: None,
        rhs: None,
        nested: None,
        forward: None,
    };
    let ingress = delivery(proof, ingress, ingress_slot, 0, names)?;
    ingress.scalar_snapshot?;
    Some(Nomination {
        ingress,
        ingress_parameter_span: parameter.span(),
        actual,
        forward,
        terminal,
        terminal_worker,
    })
}

fn unique_ingress(
    proof: &CheckedSource<'_>,
    names: &ValidatedCompilationUnitNames,
    sources: &[&ParsedFile],
    callee: DeclarationId,
    expected: UnitExpressionId,
) -> bool {
    let index = proof
        .evidence
        .relay_ingress
        .get_or_init(|| IngressIndex::build(proof.typed, names, sources));
    let Some(name) = index.unique_direct_name(names, callee, expected) else {
        return false;
    };
    proof.owned.call_may_dispatch(expected) == Some(true)
        && proof
            .evidence
            .source
            .callable_origin(proof.owned, name)
            .is_none_or(|fact| {
                fact.origin()
                    == UnitCallableOrigin::KnownFunction(UnitCallableTarget::Declaration(callee))
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun terminal(own task: move () -> Unit) { val used = task() }
fun relay(own cb: move () -> Unit): Unit { terminal(cb) }
fun runtimeValue(): Int { return 42 }
fun main(): Unit {
    val snapshot = runtimeValue()
    val callback: move () -> Unit = move { val observed = snapshot }
    relay(callback)
    println("${snapshot}")
}
"#;

    #[test]
    fn scalar_relay_accepts_direct_calls_to_unrelated_overloads() {
        let source = format!(
            "fun relay(n: Int): Unit {{}}\nfun terminal(n: Int): Unit {{}}\n{}",
            SOURCE.replace(
                "    relay(callback)",
                "    relay(7)\n    terminal(8)\n    relay(callback)",
            ),
        );
        let unit = UnitSource::analyze("scoped-copy-relay-overload.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let (program, _) = unit
            .lower_entry(unit.declaration("main", SymbolKind::Function))
            .expect("selected unrelated overloads are not extra ingress");
        crate::ssa::verify::verify_program(&program).unwrap();

        let repeated = source.replace(
            "    relay(callback)",
            "    relay(callback)\n    val other: move () -> Unit = move { val observed = snapshot }\n    relay(other)",
        );
        let unit =
            UnitSource::analyze("scoped-copy-relay-repeated-overload.ko", &repeated).unwrap();
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("main", SymbolKind::Function))
                .is_err(),
            "a second call selecting the same owning overload still blocks the relay",
        );
    }

    #[test]
    fn scalar_relay_ingress_index_handles_independent_groups_and_one_ambiguity() {
        use std::fmt::Write;

        const GROUPS: usize = 24;
        let mut source = String::from("fun runtimeValue(): Int { return 42 }\n");
        let mut body = String::from("    val snapshot = runtimeValue()\n");
        for n in 0..GROUPS {
            writeln!(
                source,
                "fun terminal{n}(own task: move () -> Unit) {{ val used = task() }}"
            )
            .unwrap();
            writeln!(
                source,
                "fun relay{n}(own cb: move () -> Unit): Unit {{ terminal{n}(cb) }}"
            )
            .unwrap();
            writeln!(source, "fun terminal{n}(n: Int): Unit {{}}").unwrap();
            writeln!(source, "fun relay{n}(n: Int): Unit {{}}").unwrap();
            writeln!(
                body,
                "    val cb{n}: move () -> Unit = move {{ val seen = snapshot }}"
            )
            .unwrap();
            writeln!(
                body,
                "    relay{n}(7)\n    terminal{n}(8)\n    relay{n}(cb{n})"
            )
            .unwrap();
        }
        // There are distinct closure values; only relay0
        // receives a second call selecting its owning overload.
        source.push_str("fun main(): Unit {\n");
        source.push_str(&body);
        source.push_str(
            "    val extra: move () -> Unit = move { val seen = snapshot }\n    relay0(extra)\n}\n",
        );
        let unit = UnitSource::analyze("scoped-copy-relay-index.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let names = unit.names();
        let typed = unit.types();
        let index = IngressIndex::build(typed, names, &[unit.parsed()]);
        let mut owning_calls = HashMap::new();
        for call in typed.calls() {
            let UnitCallTarget::Declaration(callee) = call.target() else {
                continue;
            };
            if !can_receive(typed, &UnitFunctionInstanceKey::for_entry(callee)) {
                continue;
            }
            let incoming = owning_calls.entry(callee).or_insert_with(Vec::new);
            incoming.push(call.expression());
        }
        assert_eq!(owning_calls.len(), GROUPS * 2);
        let mut ambiguous = 0;
        for (callee, incoming) in owning_calls {
            match incoming.as_slice() {
                [call] => assert!(index.unique_direct_name(names, callee, *call).is_some()),
                [first, second] => {
                    ambiguous += 1;
                    assert!(index.unique_direct_name(names, callee, *first).is_none());
                    assert!(index.unique_direct_name(names, callee, *second).is_none());
                }
                _ => panic!("unexpected owning ingress count"),
            }
        }
        assert_eq!(ambiguous, 1);
    }

    #[test]
    fn scalar_relay_verifier_rejects_terminal_dispose_before_invoke() {
        use crate::ssa::verify::{VerifyErrorKind, VerifyLocation, verify_program};

        let unit = UnitSource::analyze("scoped-copy-relay-lifecycle.ko", SOURCE).unwrap();
        unit.assert_frontend_clean();
        let (mut program, entry) = unit
            .lower_entry(unit.declaration("main", SymbolKind::Function))
            .expect("authenticated source relay");
        verify_program(&program).unwrap();

        let module = program.module_mut(entry.module()).unwrap();
        let relay_id = module
            .functions
            .iter()
            .find(|function| function.name.contains(".relay.d"))
            .unwrap()
            .id();
        let terminal = module
            .functions
            .iter_mut()
            .find(|function| function.name.contains(".terminal.d"))
            .unwrap();
        terminal.blocks[0].instructions.swap(0, 1);

        let failure = verify_program(&program).expect_err("terminal cannot dispose before invoke");
        assert!(
            failure.errors.iter().any(|error| matches!(
                (&error.location, &error.kind),
                (
                    VerifyLocation::Function(function),
                    VerifyErrorKind::OperationContract {
                        reason: "scoped owning callable cannot escape its sealed pack or direct worker",
                    },
                ) if *function == relay_id
            )),
            "{failure:?}"
        );
    }

    #[test]
    fn scalar_relay_uses_same_carrier_from_real_ingress_through_terminal() {
        let mut cases = vec![(SOURCE.to_owned(), true)];
        cases.push((SOURCE.replace("val used = task()", "val used = 0"), false));
        cases.push((
            SOURCE.replace("terminal(cb)", "val bound = cb\n    terminal(bound)"),
            false,
        ));
        cases.push((
            SOURCE.replace(
                "    relay(callback)",
                "    val unaccounted = relay\n    relay(callback)",
            ),
            false,
        ));
        for (source, accepted) in cases {
            let unit = UnitSource::analyze("scoped-copy-relay-source.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let names = unit.names();
            let typed = unit.types();
            let parsed = unit.parsed();
            let templates =
                super::super::super::collect_templates(names, typed, &[parsed]).unwrap();
            let find = |name| {
                templates
                    .iter()
                    .find(|template| template.target == UnitCallableTarget::Declaration(name))
            };
            let relay_name = unit.declaration("relay", SymbolKind::Function);
            let terminal_name = unit.declaration("terminal", SymbolKind::Function);
            let relay = find(relay_name).unwrap();
            let ingress = typed
                .calls()
                .iter()
                .find(|call| call.target() == UnitCallTarget::Declaration(relay_name))
                .unwrap();
            let potential = nominate(
                &CheckedSource {
                    source: ingress.expression().source_unit(),
                    parsed,
                    typed,
                    owned: unit.ownership(),
                    evidence: &Evidence::default(),
                },
                ingress,
                relay,
                parsed,
                names,
                &[parsed],
                |target| Some((find(target)?, parsed)),
            );
            assert_eq!(potential.is_some(), accepted, "{source}");
            if let Some(proof) = potential {
                assert_eq!(proof.terminal, terminal_name);
                assert_eq!(
                    proof.ingress.argument,
                    UnitExpressionId::new(
                        ingress.expression().source_unit(),
                        ingress.source_arguments(parsed).unwrap()[0].value
                    )
                );
                use crate::ssa::model::{EntityId, Operation};
                let entry = unit.declaration("main", SymbolKind::Function);
                let (program, entry) = unit.lower_entry(entry).expect("authenticated source relay");
                crate::ssa::verify::verify_program(&program).unwrap();
                let module = program.module(entry.module()).unwrap();
                let relay = module
                    .functions
                    .iter()
                    .find(|f| f.name.contains(".relay.d"))
                    .unwrap();
                let terminal = module
                    .functions
                    .iter()
                    .find(|f| f.name.contains(".terminal.d"))
                    .unwrap();
                let [formal] = relay.blocks[0].parameters.as_slice() else {
                    panic!("one original formal");
                };
                let [direct] = relay.instructions.as_slice() else {
                    panic!("only the forwarding call");
                };
                assert!(matches!(&direct.operation, Operation::DirectCall {
                    callee, receiver: None, arguments
                } if *callee == terminal.id() && arguments.as_slice() == [*formal]));
                let [EntityId::Value(terminal_owner)] = terminal.blocks[0].parameters.as_slice()
                else {
                    panic!("one terminal owner");
                };
                let [invoke, drop, unit] = terminal.instructions.as_slice() else {
                    panic!("terminal invoke, drop, then inert Unit binding");
                };
                assert!(matches!(
                    unit.operation,
                    Operation::Constant(crate::ssa::model::ScalarConstant::Unit)
                ));
                assert!(
                    matches!(invoke.operation, Operation::CallableInvoke { callable, .. } if callable == *terminal_owner)
                );
                assert!(
                    matches!(drop.operation, Operation::Drop { owner } if owner == *terminal_owner)
                );
                let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                let relay_name = format!("@f{}.{}(", relay.id().index(), relay.name);
                let terminal_name = format!("@f{}.{}(", terminal.id().index(), terminal.name);
                let relay_body = ir
                    .lines()
                    .skip_while(|line| !line.starts_with("define ") || !line.contains(&relay_name))
                    .take_while(|line| *line != "}")
                    .collect::<Vec<_>>();
                assert!(
                    relay_body
                        .iter()
                        .any(|line| line.contains("notail call void")
                            && line.contains(&terminal_name)),
                    "{ir}"
                );
                assert!(
                    relay_body
                        .iter()
                        .all(|line| !line.contains("llvm.lifetime.")),
                    "{relay_body:?}"
                );
                let output = crate::native_tests::emit_link_and_run(
                    "scoped-copy-relay-source.ko",
                    &source,
                    "main",
                );
                crate::native_tests::boxed_enum_tests::assert_success(&output, b"42\n");
            } else {
                assert!(
                    unit.lower_entry(unit.declaration("main", SymbolKind::Function))
                        .is_err(),
                    "{source}"
                );
            }
        }
    }
}
