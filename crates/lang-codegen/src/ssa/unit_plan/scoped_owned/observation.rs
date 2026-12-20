//! Admit only the typed builtin one-part snapshot print; the SSA gate must
//! independently certify its real read, append, and complete retirements.
use super::*;
use lang_frontend::type_checking::{UnitDisplayTarget, UnitInterpolationPart};

pub(super) fn allows_scoped_print(
    proof: &CheckedSource<'_>,
    names: &ValidatedCompilationUnitNames,
    formation: UnitExpressionId,
    root: UnitSymbolId,
    int: UnitTypeId,
) -> bool {
    (|| {
        let parsed = proof.parsed;
        let ast = parsed.ast();
        let node = ast.expressions().get(formation.expression()).ok()?;
        if formation.source_unit() != proof.source || root.source_unit() != proof.source {
            return None;
        }
        let Some(print) = proof.evidence.source.unique_print(proof, node.span())? else {
            return Some(());
        };
        if !is_unit(proof.typed, print.return_type())
            || print.aborts()
            || print.receiver().is_some()
        {
            return None;
        }
        let Expression::Lambda {
            move_span: Some(_),
            parameters,
            body,
            ..
        } = node.payload()
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let ([only], []) = (elements.as_slice(), parameters.as_slice()) else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        if UnitExpressionId::new(proof.source, *expression) != print.expression() {
            return None;
        }
        let [mapping] = print.arguments() else {
            return None;
        };
        let raw = print.source_arguments(parsed)?;
        let [arg] = raw.as_slice() else { return None };
        if arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
            ) != (0, 0, ParameterMode::Borrow)
            || mapping.crosses_thread()
            || proof.typed.types().get(mapping.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let actual = UnitExpressionId::new(proof.source, arg.value);
        let [
            UnitInterpolationPart::Format {
                operand,
                target: UnitDisplayTarget::Builtin(BuiltinType::Int),
            },
        ] = proof.typed.interpolation_plan(actual)?
        else {
            return None;
        };
        if operand.source_unit() != proof.source
            || proof.typed.expression_type(*operand) != Some(int)
        {
            return None;
        }
        let source = names.names().source_units().get(proof.source.index())?;
        if source.source_unit() != proof.source {
            return None;
        }
        let mut local = proof.evidence.local_names.borrow_mut();
        if local
            .entry(proof.source)
            .or_insert_with(|| swap::Names::new(proof.source, source.resolution()))
            .reference(parsed, operand.expression())
            != Some(root)
        {
            return None;
        }
        let drop = proof
            .evidence
            .source
            .unique_call_return_drop(proof.owned, print.expression())?;
        if drop.target() != UnitDropTarget::Temporary(actual) || drop.is_conditional_temporary() {
            return None;
        }
        Some(())
    })()
    .is_some()
}

#[cfg(test)]
mod tests {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, unit_source::UnitSource},
        ssa::{
            model::{EntityId, Operation},
            verify::scoped_effects,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun terminal(own task: move () -> Unit) { val used = task() }
fun relay(own cb: move () -> Unit): Unit { terminal(cb) }
fun runtimeValue(): Int { return -37 }
fun main(): Unit {
    val snapshot = runtimeValue()
    val cb: move () -> Unit = move { println("${snapshot}") }
    relay(cb)
}
"#;

    #[test]
    fn owned_scalar_snapshot_observation_prints_only_from_the_actual_relay_thunk() {
        let unit = UnitSource::analyze("owned-scalar-observation.ko", SOURCE).unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let (mut program, entry) = unit
            .lower_entry(main)
            .expect("exact one-snapshot interpolation");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module_mut(entry.module()).unwrap();
        let driver = module.function(entry).unwrap();
        let [thunk] = driver
            .instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::ClosureConstruct { thunk, .. } => Some(thunk),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exactly one formed thunk");
        };
        assert!(
            !driver
                .instructions
                .iter()
                .any(|inst| matches!(inst.operation, Operation::PrintString { .. }))
        );
        let function = module.function_mut(thunk).unwrap();
        let [EntityId::Loan(wrong_loan)] = function.instructions[0].results[..] else {
            panic!("field loan");
        };
        let [EntityId::Value(wrong_owner)] = function.instructions[2].results[..] else {
            panic!("fragment owner");
        };
        let good_print = std::mem::replace(
            &mut function.instructions[8].operation,
            Operation::PrintString { value: wrong_loan },
        );
        assert!(
            matches!(scoped_effects::certify_source_packs(module), Err(scoped_effects::ScopedEffectError::UncertifiedThunk(id)) if id == thunk)
        );
        let function = module.function_mut(thunk).unwrap();
        function.instructions[8].operation = good_print;
        let good_drop = std::mem::replace(
            &mut function.instructions[10].operation,
            Operation::Drop { owner: wrong_owner },
        );
        assert!(
            matches!(scoped_effects::certify_source_packs(module), Err(scoped_effects::ScopedEffectError::UncertifiedThunk(id)) if id == thunk)
        );
        module.function_mut(thunk).unwrap().instructions[10].operation = good_drop;
        scoped_effects::certify_source_packs(module).unwrap();
        let output =
            crate::native_tests::emit_link_and_run("owned-scalar-observation.ko", SOURCE, "main");
        assert_success(&output, b"-37\n");
    }

    #[test]
    fn scalar_relay_verifier_rejects_other_result_of_same_initializer_callee() {
        use crate::ssa::{
            model::ClosureCaptureOperand,
            verify::{VerifyErrorKind, VerifyLocation, verify_program},
        };

        let source = SOURCE.replace(
            "    val snapshot = runtimeValue()",
            "    val unrelated = runtimeValue()\n    val snapshot = runtimeValue()",
        );
        let unit = UnitSource::analyze("owned-scalar-exact-origin.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let (mut program, entry) = unit
            .lower_entry(unit.declaration("main", SymbolKind::Function))
            .expect("both ordinary calls and the authenticated relay");
        verify_program(&program).unwrap();

        let module = program.module_mut(entry.module()).unwrap();
        let relay = module
            .functions
            .iter()
            .find(|function| function.name.contains(".relay.d"))
            .unwrap()
            .id();
        let driver = module.function_mut(entry).unwrap();
        let initializer = no_argument_call_results(driver);
        let [first, second] = initializer.as_slice() else {
            panic!("both ordinary runtime Int values");
        };
        assert_ne!(first, second);
        assert_eq!(
            driver.entity(EntityId::Value(*first)).unwrap().ty,
            driver.entity(EntityId::Value(*second)).unwrap().ty,
        );
        let construct = driver
            .instructions
            .iter_mut()
            .find(|instruction| matches!(instruction.operation, Operation::ClosureConstruct { .. }))
            .unwrap();
        let Operation::ClosureConstruct { captures, .. } = &mut construct.operation else {
            unreachable!("selected closure formation");
        };
        assert_eq!(captures.as_slice(), [ClosureCaptureOperand::Owned(*second)]);
        captures[0] = ClosureCaptureOperand::Owned(*first);

        let failure =
            verify_program(&program).expect_err("the other same-type result is not the snapshot");
        assert!(
            failure.errors.iter().any(|error| matches!(
                (&error.location, &error.kind),
                (VerifyLocation::Function(function), VerifyErrorKind::OperationContract {
                    reason: "scoped owning callable cannot escape its sealed pack or direct worker",
                }) if *function == relay
            )),
            "{failure:?}"
        );
    }

    fn twin_scalar_relays() -> (
        crate::ssa::model::Program,
        crate::ssa::model::FunctionId,
        [crate::ssa::model::FunctionId; 2],
    ) {
        use crate::ssa::verify::verify_program;

        const TWO_RELAYS: &str = r#"fun terminalA(own task: move () -> Unit) { val used = task() }
fun terminalB(own task: move () -> Unit) { val used = task() }
fun relayA(own cb: move () -> Unit): Unit { terminalA(cb) }
fun relayB(own cb: move () -> Unit): Unit { terminalB(cb) }
fun first(): Int { return 14 }
fun second(): Int { return 27 }
fun main(): Unit {
    val a = first()
    val cbA: move () -> Unit = move { println("${a}") }
    val b = second()
    val cbB: move () -> Unit = move { println("${b}") }
    relayA(cbA)
    relayB(cbB)
}
"#;
        let unit = UnitSource::analyze("scoped-relay-source-delivery.ko", TWO_RELAYS).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("main", SymbolKind::Function))
            .expect("two independent ordinary scoped relays");
        verify_program(&program).unwrap();

        let module = program.module(entry.module()).unwrap();
        let relay = [".relayA.d", ".relayB.d"].map(|stem| {
            module
                .functions
                .iter()
                .find(|function| function.name.contains(stem))
                .unwrap()
                .id()
        });
        (program, entry, relay)
    }

    #[test]
    fn scalar_relay_verifier_rejects_delivery_to_other_valid_relay() {
        let (mut program, entry, relay) = twin_scalar_relays();
        let module = program.module_mut(entry.module()).unwrap();
        let driver = module.function_mut(entry).unwrap();
        let mut changed = 0;
        // All closures, capture operands, packs and in-block positions remain
        // intact. The two written consumers do not own each other's closures.
        for instruction in &mut driver.instructions {
            if let Operation::DirectCall { callee, .. } = &mut instruction.operation
                && let Some(index) = relay.iter().position(|id| id == callee)
            {
                *callee = relay[1 - index];
                changed += 1;
            }
        }
        assert_eq!(changed, 2);
        require_wrong_relay_rejection(&program, relay);
    }

    #[test]
    fn scalar_relay_verifier_rejects_exchanged_intact_pack_payloads() {
        use crate::ssa::model::Definition;

        let (mut program, entry, relay) = twin_scalar_relays();
        let driver = program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(entry)
            .unwrap();
        let packs = driver
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::PackScopedOwningCallable { payload } => Some((instruction.id, payload)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(first, a), (second, b)] = packs.as_slice() else {
            panic!("two independent owned packs");
        };
        assert_ne!(a, b);
        let first_pack = driver.instruction(*first).unwrap();
        assert_eq!(first_pack.block, driver.instruction(*second).unwrap().block);
        let block = driver.block(first_pack.block).unwrap();
        let position = |id| {
            block
                .instructions
                .iter()
                .position(|&row| row == id)
                .unwrap()
        };
        for payload in [*a, *b] {
            let Definition::InstructionResult { instruction, .. } =
                driver.entity(EntityId::Value(payload)).unwrap().definition
            else {
                panic!("real authored formation");
            };
            let formation = driver.instruction(instruction).unwrap();
            assert_eq!(formation.block, block.id);
            assert!(matches!(
                formation.operation,
                Operation::ClosureConstruct { .. }
            ));
            assert!(position(instruction) < position(*first));
            assert!(position(instruction) < position(*second));
        }

        // Exchange entire ClosureConstruct results, not the captures or call
        // destinations. Both definitions dominate both uses and remain linear.
        driver.instructions[first.index()].operation =
            Operation::PackScopedOwningCallable { payload: *b };
        driver.instructions[second.index()].operation =
            Operation::PackScopedOwningCallable { payload: *a };
        require_wrong_relay_rejection(&program, relay);
    }

    fn require_wrong_relay_rejection(
        program: &crate::ssa::model::Program,
        relay: [crate::ssa::model::FunctionId; 2],
    ) {
        use crate::ssa::verify::{VerifyErrorKind, VerifyLocation, verify_program};

        let failure = verify_program(program).expect_err("whole closure at wrong written ingress");
        assert!(
            !failure.errors.iter().any(|error| matches!(
                error.kind,
                VerifyErrorKind::UseBeforeDefinition { .. }
                    | VerifyErrorKind::NonDominatingUse { .. }
            )),
            "{failure:?}"
        );
        for relay in relay {
            assert!(
                failure.errors.iter().any(|error| matches!(
                    (&error.location, &error.kind),
                    (VerifyLocation::Function(function), VerifyErrorKind::OperationContract {
                        reason: "scoped owning callable cannot escape its sealed pack or direct worker",
                    }) if *function == relay
                )),
                "{failure:?}"
            );
        }
    }

    fn no_argument_call_results(
        driver: &crate::ssa::model::Function,
    ) -> Vec<crate::ssa::model::ValueId> {
        driver
            .instructions
            .iter()
            .filter_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (
                        Operation::DirectCall {
                            receiver: None,
                            arguments,
                            ..
                        },
                        [EntityId::Value(result)],
                    ) if arguments.is_empty() => Some(*result),
                    _ => None,
                }
            })
            .collect()
    }

    #[test]
    fn owned_scalar_snapshot_observation_refuses_other_print_shapes() {
        for body in [
            r#"println("x${snapshot}")"#,
            r#"println("${snapshot + 1}")"#,
            r#"println("${snapshot}"); println("${snapshot}")"#,
        ] {
            let source = SOURCE.replace(r#"println("${snapshot}")"#, body);
            let unit = UnitSource::analyze("other-owned-scalar-observation.ko", &source).unwrap();
            unit.assert_frontend_clean();
            assert!(
                unit.lower_entry(unit.declaration("main", SymbolKind::Function))
                    .is_err(),
                "{source}"
            );
        }
    }
}
