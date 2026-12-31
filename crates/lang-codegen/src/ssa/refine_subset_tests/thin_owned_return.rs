//! TM01: actual thin-owned workers return the precise owned value, not their callback formal.
use super::observe_routing;
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        model::{
            EntityId, EntityType, Function, Instruction, InstructionId, Operation, Origin, Program,
            SsaTypeKind, TerminatorKind, ValueId,
        },
        verify::{VerifyErrorKind, verify_program},
    },
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoweringFacts},
    type_checking::{UnitCallTarget, UnitTypeKind},
};

const CASES: &[(&str, &str, bool)] = &[
    (
        "direct-int",
        include_str!("../unit_plan_tests/fixtures/cb03_owned_no_capture.ko"),
        false,
    ),
    (
        "relay-int",
        include_str!("../unit_plan_tests/fixtures/cb03_owned_forwarded.ko"),
        true,
    ),
    (
        "direct-long",
        include_str!("../unit_plan_tests/fixtures/tm01_return/direct-long.ko"),
        false,
    ),
    (
        "relay-long",
        include_str!("../unit_plan_tests/fixtures/tm01_return/relay-long.ko"),
        true,
    ),
    (
        "direct-float",
        include_str!("../unit_plan_tests/fixtures/tm01_return/direct-float.ko"),
        false,
    ),
    (
        "relay-float",
        include_str!("../unit_plan_tests/fixtures/tm01_return/relay-float.ko"),
        true,
    ),
    (
        "direct-string",
        include_str!("../unit_plan_tests/fixtures/tm01_return/direct-string.ko"),
        false,
    ),
    (
        "relay-string",
        include_str!("../unit_plan_tests/fixtures/tm01_return/relay-string.ko"),
        true,
    ),
    (
        "direct-returned",
        include_str!("../unit_plan_tests/fixtures/tm01_return/direct-returned.ko"),
        false,
    ),
    (
        "relay-returned",
        include_str!("../unit_plan_tests/fixtures/tm01_return/relay-returned.ko"),
        true,
    ),
];

fn sole_result(instruction: &Instruction) -> ValueId {
    let [EntityId::Value(value)] = instruction.results.as_slice() else {
        panic!("single actual value result: {instruction:?}");
    };
    *value
}

fn sole_formal(function: &Function) -> ValueId {
    let [EntityId::Value(value)] = function.blocks[0].parameters.as_slice() else {
        panic!("one actual value formal");
    };
    *value
}

fn returned(function: &Function, value: ValueId) {
    let [block] = function.blocks.as_slice() else {
        panic!("one actual terminal block");
    };
    assert!(matches!(block.terminator.as_ref().map(|term| &term.kind),
        Some(TerminatorKind::Return { values }) if values == &[value]));
}

fn source_function<'a>(
    program: &'a Program,
    unit: &UnitSource,
    name: &str,
    routes: &[String],
) -> &'a Function {
    let span = unit.declaration_span(unit.declaration(name, SymbolKind::Function));
    let matches = program.modules[0]
        .functions
        .iter()
        .filter(|function| matches!(&function.origin, Origin::Source(actual) if *actual == span))
        .collect::<Vec<_>>();
    let [function] = matches.as_slice() else {
        panic!("one authored selected function {name}");
    };
    assert!(
        routes.contains(&function.name),
        "ordinary Refine expected: {routes:?}"
    );
    function
}

fn actual_call<'a>(function: &'a Function, target: &Function) -> &'a Instruction {
    let calls = function.instructions.iter().filter(|op| matches!(
        &op.operation, Operation::DirectCall { callee, receiver: None, .. } if *callee == target.id()
    )).collect::<Vec<_>>();
    let [call] = calls.as_slice() else {
        panic!("one actual directed call");
    };
    call
}

// Ordinary, real Unit roots in both supported document layouts. The CLI counterpart
// separately builds the identical two-file project; this assertion cannot be
// satisfied by a successful Compatibility fallback.
#[test]
fn thin_owned_return_families_use_refine_and_transfer_exact_results() {
    for &(label, text, relayed) in CASES {
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("tm01-return.ko", text)
            } else {
                UnitSource::analyze("tm01-return.ko", text)
            }
            .expect(label);
            unit.assert_frontend_clean();
            let terminal_decl = unit.declaration("callOnce", SymbolKind::Function);
            let outer_decl = if relayed {
                unit.declaration("relay", SymbolKind::Function)
            } else {
                terminal_decl
            };
            let outer = unit
                .types()
                .calls()
                .iter()
                .filter(|call| call.target() == UnitCallTarget::Declaration(outer_decl))
                .collect::<Vec<_>>();
            let [outer] = outer.as_slice() else {
                panic!("actual outer source call")
            };
            let receipt = unit
                .ownership()
                .thin_owned_delivery_at(outer.expression())
                .expect("real normal-return receipt");
            assert_eq!(receipt.result_type(), outer.return_type());
            let signature = unit
                .types()
                .signatures()
                .declaration(terminal_decl)
                .unwrap()
                .callable()
                .unwrap();
            let [parameter] = signature.parameters() else {
                panic!("one terminal source formal");
            };
            let symbol = parameter.symbol().unwrap();
            let invocations = unit
                .types()
                .calls()
                .iter()
                .filter(|call| call.target() == UnitCallTarget::FunctionValue)
                .collect::<Vec<_>>();
            let [invocation] = invocations.as_slice() else {
                panic!("one authored terminal invocation");
            };
            let rows = unit
                .ownership()
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(symbol))
                .collect::<Vec<_>>();
            let [formal_drop] = rows.as_slice() else {
                panic!("one source-qualified terminal formal cleanup");
            };
            assert!(!formal_drop.is_conditional_temporary());
            if label.ends_with("-returned") {
                assert_eq!(
                    formal_drop.point(),
                    UnitDropPoint::ControlTransfer(invocation.expression())
                );
            } else {
                assert_eq!(
                    formal_drop.point(),
                    UnitDropPoint::CallReturn(invocation.expression())
                );
            }
            let authored_call = unit
                .parsed()
                .ast()
                .expressions()
                .get(outer.expression().expression())
                .unwrap()
                .span();

            let (lowered, routes) = observe_routing(|| {
                unit.lower_entry(unit.declaration("main", SymbolKind::Function))
            });
            let (mut program, entry) = lowered.expect(label);
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            let module = &program.modules[0];
            let caller = source_function(&program, &unit, "main", &routes);
            let terminal = source_function(&program, &unit, "callOnce", &routes);
            let outer_worker = if relayed {
                source_function(&program, &unit, "relay", &routes)
            } else {
                terminal
            };
            let formal = sole_formal(terminal);
            let [result_type] = terminal.return_types.as_slice() else {
                panic!("one exact physical result")
            };
            let result_type = *result_type;
            let EntityType::Value(callable_ty) =
                terminal.entity(EntityId::Value(formal)).unwrap().ty
            else {
                panic!("actual callback")
            };
            assert!(
                matches!(module.type_kind(callable_ty), Some(SsaTypeKind::FunctionPointer { signature })
                if signature.parameters.is_empty() && signature.returns == [result_type] && !signature.never_returns)
            );
            let [invoke, cleanup] = terminal.instructions.as_slice() else {
                panic!("terminal invoke then cleanup")
            };
            assert!(
                matches!(&invoke.operation, Operation::CallableInvoke { callable, arguments } if *callable == formal && arguments.is_empty())
            );
            let result = sole_result(invoke);
            assert_eq!(
                terminal.entity(EntityId::Value(result)).unwrap().ty,
                EntityType::Value(result_type)
            );
            assert_eq!(cleanup.operation, Operation::Drop { owner: formal });
            assert_eq!(cleanup.origin.span(), formal_drop.value_origin());
            returned(terminal, result);
            if relayed {
                let relay_formal = sole_formal(outer_worker);
                let [forward] = outer_worker.instructions.as_slice() else {
                    panic!("relay has no local cleanup of transferred formal or result")
                };
                assert!(
                    matches!(&forward.operation, Operation::DirectCall { callee, receiver: None, arguments } if *callee == terminal.id() && arguments.as_slice() == [EntityId::Value(relay_formal)])
                );
                let forwarded = sole_result(forward);
                assert_eq!(outer_worker.return_types, [result_type]);
                assert_eq!(
                    outer_worker.entity(EntityId::Value(forwarded)).unwrap().ty,
                    EntityType::Value(result_type)
                );
                returned(outer_worker, forwarded);
            }
            let outer_call = actual_call(caller, outer_worker);
            assert_eq!(outer_call.origin.span(), authored_call);
            let Operation::DirectCall { arguments, .. } = &outer_call.operation else {
                unreachable!()
            };
            let [EntityId::Value(callback)] = arguments.as_slice() else {
                panic!("actual formed thin callback")
            };
            let formations = caller
                .instructions
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::FunctionAddress { .. })
                        && inst.results == [EntityId::Value(*callback)]
                })
                .collect::<Vec<_>>();
            let [formation] = formations.as_slice() else {
                panic!("call operand must be the actual formation")
            };
            assert_eq!(formation.origin.span(), receipt.origin());
            let Operation::FunctionAddress { target: thunk } = &formation.operation else {
                unreachable!()
            };
            assert_eq!(module.function(*thunk).unwrap().return_types, [result_type]);
            let caller_result = sole_result(outer_call);
            assert_eq!(
                caller.entity(EntityId::Value(caller_result)).unwrap().ty,
                EntityType::Value(result_type)
            );
            match unit.types().types().get(receipt.result_type()) {
                Some(UnitTypeKind::Builtin(lang_frontend::type_checking::BuiltinType::String)) => {
                    assert!(matches!(
                        module.type_kind(result_type),
                        Some(SsaTypeKind::StringOwner)
                    ));
                }
                Some(UnitTypeKind::Nominal { declaration, .. }) => {
                    assert!(matches!(
                        module.type_kind(result_type),
                        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
                    ));
                    let descriptor = unit
                        .types()
                        .signatures()
                        .declaration(*declaration)
                        .unwrap()
                        .nominal()
                        .unwrap()
                        .deinit()
                        .unwrap();
                    let body_span = unit
                        .parsed()
                        .ast()
                        .items()
                        .get(descriptor.item().item())
                        .unwrap()
                        .span();
                    let deinit = module
                        .function(
                            *module
                                .deinits
                                .get(&result_type)
                                .expect("concrete destructor"),
                        )
                        .unwrap();
                    assert_eq!(deinit.origin.span(), body_span);
                }
                _ => {
                    assert!(matches!(
                        module.type_kind(result_type),
                        Some(SsaTypeKind::Integer { .. } | SsaTypeKind::Float32)
                    ));
                }
            }
            let move_only = label.ends_with("-string") || label.ends_with("-returned");
            let drops = caller
                .instructions
                .iter()
                .filter(|inst| {
                    inst.operation
                        == (Operation::Drop {
                            owner: caller_result,
                        })
                })
                .collect::<Vec<_>>();
            if move_only {
                let [drop] = drops.as_slice() else {
                    panic!("one caller-owned result cleanup, not a callee retirement")
                };
                let terminal_cleanup = cleanup.id;
                let caller_cleanup = drop.id;
                check_owner_mutations(
                    &mut program,
                    terminal_cleanup,
                    result,
                    caller_cleanup,
                    caller_result,
                );
            } else {
                assert!(drops.is_empty(), "no Copyable result cleanup");
            }
        }
    }
}

fn drop_operation(program: &mut Program, at: InstructionId, operation: Operation) -> Operation {
    let function = program
        .module_mut(at.function().module())
        .unwrap()
        .function_mut(at.function())
        .unwrap();
    std::mem::replace(&mut function.instructions[at.index()].operation, operation)
}

fn check_owner_mutations(
    program: &mut Program,
    terminal_cleanup: InstructionId,
    returned: ValueId,
    caller_cleanup: InstructionId,
    owner: ValueId,
) {
    // Same actual physical result, but the terminal erroneously destroys it instead
    // of its formal: this must not be returned to an owning caller.
    let original = drop_operation(
        program,
        terminal_cleanup,
        Operation::Drop { owner: returned },
    );
    let errors = verify_program(program).expect_err("retired result cannot be returned");
    assert!(errors.errors.iter().any(|error| matches!(error.kind, VerifyErrorKind::ValueUnavailable { value } if value == returned)), "{errors:?}");
    drop_operation(program, terminal_cleanup, original);

    // Replacing the result's caller Drop leaves a valid zero-result operation
    // in its original block, not a dangling instruction ID.
    let original = drop_operation(
        program,
        caller_cleanup,
        Operation::PrintLiteral {
            bytes: b"mutation\n".to_vec(),
        },
    );
    let errors = verify_program(program).expect_err("returned owner must be retired in caller");
    assert!(errors.errors.iter().any(|error| matches!(error.kind, VerifyErrorKind::MissingOwnedExit { value } if value == owner)), "{errors:?}");
    drop_operation(program, caller_cleanup, original);
    verify_program(program).unwrap();

    let function = program
        .module_mut(caller_cleanup.function().module())
        .unwrap()
        .function_mut(caller_cleanup.function())
        .unwrap();
    let cleanup = function.instruction(caller_cleanup).unwrap().clone();
    let block = cleanup.block;
    let saved = function.blocks[block.index()].terminator.take();
    let (extra, results) = function
        .append_instruction(block, Operation::Drop { owner }, vec![], cleanup.origin)
        .unwrap();
    assert!(results.is_empty());
    let instructions = &mut function.blocks[block.index()].instructions;
    assert_eq!(instructions.pop(), Some(extra));
    let position = instructions
        .iter()
        .position(|id| *id == caller_cleanup)
        .unwrap();
    instructions.insert(position + 1, extra);
    function.blocks[block.index()].terminator = saved;
    let errors = verify_program(program).expect_err("returned owner cannot be retired twice");
    assert!(errors.errors.iter().any(|error| matches!(error.kind, VerifyErrorKind::ValueUnavailable { value } if value == owner)), "{errors:?}");
}
