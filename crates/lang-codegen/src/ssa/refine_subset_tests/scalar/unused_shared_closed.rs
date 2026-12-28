//! Exact default-Unit controls for closed Int arithmetic, not a new general ABI.
use super::*;
use crate::ssa::model::{
    AbortReason, CheckedArithmeticOperator as Arithmetic, Definition, Edge, EntityId, EntityType,
    Function, LoanKind, Origin, Ownership, ScalarConstant, SsaTypeId, SsaTypeKind, TerminatorKind,
    ValueId,
};

pub(super) fn assert_ordinary_routes() {
    for (source, expected, token) in [
        ("fun f(s: String): Int = 1", &[][..], false),
        ("fun f(s: String): Int = (1)", &[][..], false),
        (
            "fun f(s: String): Int = 1 + 0",
            &[Arithmetic::Add][..],
            false,
        ),
        (
            "fun f(s: String): Int = (1 + 0)",
            &[Arithmetic::Add][..],
            false,
        ),
        (
            "fun f(s: String): Int = ((2 + 3) * 4) - 1",
            &[Arithmetic::Add, Arithmetic::Multiply, Arithmetic::Subtract][..],
            false,
        ),
        ("class Token()\nfun f(t: Token): Int = 1", &[][..], true),
        (
            "class Token()\nfun f(t: Token): Int = (2 + 3)",
            &[Arithmetic::Add][..],
            true,
        ),
        (
            "fun f(s: String): Int = 2147483647 + 1",
            &[Arithmetic::Add][..],
            false,
        ),
        (
            "fun f(s: String): Int = 1 / 0",
            &[Arithmetic::Divide][..],
            false,
        ),
    ] {
        let mut sources = SourceMap::new();
        let (source_id, file) = parsed(&mut sources, "closed-scalar.ko", source);
        let (environment, types) = standard_environments();
        for input in [
            SourceUnitInput::new("root", "closed-scalar.ko", source_id, &file),
            SourceUnitInput::memory_document(source_id, &file),
        ] {
            let inputs = [input];
            let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
            let [declaration] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|d| d.name() == "f")
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact original f declaration")
            };
            let origin = Origin::Source(file.ast().items().get(declaration.root()).unwrap().span());
            let (lowered, routes) = observe_routing(|| {
                lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    declaration.id(),
                )
            });
            let (program, entry) = lowered.unwrap_or_else(|e| panic!("{source}: {e:?}"));
            let module = program.module(entry.module()).unwrap();
            let function = module.function(entry).unwrap();
            assert_eq!(function.origin, origin);
            assert_eq!(
                module
                    .functions
                    .iter()
                    .filter(|f| f.origin == origin)
                    .count(),
                1
            );
            assert!(routes.contains(&function.name), "{source}: {routes:?}");
            let [input @ EntityId::Loan(_)] = function
                .block(function.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("exact Shared formal")
            };
            let EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } = function.entity(*input).unwrap().ty
            else {
                panic!("the callee borrows caller storage")
            };
            let formal = module.types.get(target.index()).unwrap();
            if token {
                use lang_frontend::{
                    name_resolution::SymbolKind,
                    ownership_checking::OwnershipBindingKind,
                    type_checking::{NominalKind, ParameterMode, UnitTypeKind},
                };
                let typed = typed.types();
                let signature = typed
                    .signatures()
                    .declaration(declaration.id())
                    .unwrap()
                    .callable()
                    .unwrap();
                let [parameter] = signature.parameters() else {
                    panic!("original typed f formal")
                };
                let symbol = parameter.symbol().unwrap();
                let ty = parameter.ty();
                let nominal_type = typed.types().get(ty).unwrap();
                eprintln!(
                    "closed scalar nominal function={entry:?} parameter={parameter:?} concrete={ty:?} typed={nominal_type:?} actual={formal:?} origin={:?}",
                    program.type_origin(target)
                );
                assert_eq!(parameter.name(), Some("t"));
                assert_eq!(parameter.mode(), ParameterMode::Borrow);
                assert_eq!(symbol.source_unit(), declaration.source_unit());
                assert_eq!(typed.symbol_type(symbol), Some(ty));
                assert_eq!(
                    owned.ownership().binding_kind(symbol),
                    Some(OwnershipBindingKind::Shared)
                );
                let UnitTypeKind::Nominal {
                    declaration: classifier,
                    arguments,
                } = nominal_type
                else {
                    panic!("original concrete Token nominal parameter")
                };
                assert!(arguments.is_empty());
                let [original] = names
                    .names()
                    .index()
                    .declarations()
                    .iter()
                    .filter(|d| {
                        d.id() == *classifier
                            && d.kind() == SymbolKind::Classifier
                            && d.source_unit() == declaration.source_unit()
                            && file.roots().contains(&d.root())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("exact source-qualified Token classifier")
                };
                assert_eq!(original.name(), "Token");
                assert_eq!(sources.slice(original.name_span()).unwrap(), "Token");
                let nominal = typed
                    .signatures()
                    .declaration(*classifier)
                    .unwrap()
                    .nominal()
                    .unwrap();
                assert_eq!(nominal.kind(), NominalKind::Class);
                assert!(nominal.fields().is_empty() && nominal.type_parameters().is_empty());
                assert_eq!(typed.is_resource_type(ty), Some(false));
                // Runtime storage identities are keyed by the original declaration
                // and concrete Unit type, never by their user-visible spelling.
                let expected = format!("class#d{}.u{}", classifier.index(), ty.index());
                let SsaTypeKind::HeapOwner {
                    name,
                    payload: Some(payload),
                    boxed: false,
                } = formal
                else {
                    panic!("actual original nominal heap owner: {formal:?}")
                };
                let payload_type = module.types.get(payload.index()).unwrap();
                eprintln!(
                    "closed scalar nominal expected={expected} target={target:?} actual={formal:?} payload={payload:?} layout={payload_type:?} origin={:?}",
                    program.type_origin(*payload)
                );
                assert_eq!(name, &expected);
                assert_eq!(target.module(), payload.module());
                assert_eq!(
                    payload_type,
                    &SsaTypeKind::Aggregate {
                        name: format!("{expected}.payload"),
                        fields: Vec::new(),
                        ownership: Ownership::Copyable,
                    }
                );
                assert_eq!(
                    module.types.iter().filter(|kind| *kind == formal).count(),
                    1
                );
                let owner_origin = program
                    .type_origin(target)
                    .expect("original nominal registry origin");
                assert_eq!(owner_origin.declaration, original.name_span());
                assert_eq!(owner_origin.primary.source_id(), source_id);
                assert!(!sources.slice(owner_origin.primary).unwrap().is_empty());
                assert_eq!(program.type_origin(*payload), Some(owner_origin));
            } else {
                assert_eq!(formal, &SsaTypeKind::StringOwner);
            }
            let [int] = function.return_types.as_slice() else {
                panic!("scalar Int return")
            };
            assert_eq!(
                module.types.get(int.index()),
                Some(&SsaTypeKind::Integer {
                    bits: 32,
                    signed: true
                })
            );
            assert!(function.receiver.is_none() && function.borrow_return.is_none());
            let mut operations = Vec::new();
            let mut final_value = None;
            let mut constants = Vec::new();
            let mut continuation = None;
            for inst in &function.instructions {
                assert!(!inst.operation.entities().contains(input));
                match inst.operation {
                    Operation::Constant(ScalarConstant::Integer(literal)) => {
                        let span = inst.origin.span();
                        assert_eq!(span.source_id(), source_id);
                        let spelling = source
                            .get(span.start()..span.end())
                            .expect("actual literal source span");
                        assert_eq!(spelling.parse::<i128>().ok(), Some(literal));
                        let [EntityId::Value(value)] = inst.results.as_slice() else {
                            panic!("integer value")
                        };
                        final_value = Some(*value);
                        constants.push(*value);
                        assert_eq!(
                            function.entity(EntityId::Value(*value)).unwrap().ty,
                            EntityType::Value(*int)
                        );
                    }
                    Operation::CheckedArithmetic {
                        operator,
                        left,
                        right,
                    } => {
                        operations.push(operator);
                        assert!(file.ast().expressions().iter().any(|(_, node)| {
                            node.span() == inst.origin.span() && matches!(node.payload(),
                                lang_frontend::parser::Expression::Binary { operator: op, .. }
                                    if crate::ssa::closure::integer::checked_operator(*op) == Some(operator))
                        }), "actual checked operation must match original source expression");
                        let [EntityId::Value(value), EntityId::Value(failed)] =
                            inst.results.as_slice()
                        else {
                            panic!("actual arithmetic result and failure")
                        };
                        assert_eq!(
                            constants.last().copied(),
                            Some(right),
                            "fixture RHS is the emitted literal"
                        );
                        if let Some((block, previous_result)) = continuation {
                            assert_eq!(
                                (inst.block, left),
                                (block, previous_result),
                                "the next left-associated operation must use the transported result"
                            );
                        } else {
                            assert_eq!(
                                constants.as_slice(),
                                &[left, right],
                                "first operands are the exact emitted literals"
                            );
                        }
                        assert_eq!(
                            function.entity(EntityId::Value(*value)).unwrap().definition,
                            Definition::InstructionResult {
                                instruction: inst.id,
                                index: 0
                            }
                        );
                        assert_eq!(
                            function
                                .entity(EntityId::Value(*failed))
                                .unwrap()
                                .definition,
                            Definition::InstructionResult {
                                instruction: inst.id,
                                index: 1
                            }
                        );
                        let split = function
                            .block(inst.block)
                            .unwrap()
                            .terminator
                            .as_ref()
                            .unwrap();
                        let TerminatorKind::Conditional {
                            condition,
                            when_true,
                            when_false,
                        } = &split.kind
                        else {
                            panic!("actual checked arithmetic split")
                        };
                        assert_eq!(*condition, *failed);
                        assert_eq!(split.origin, inst.origin);
                        assert!(split.abort.is_none());
                        let EntityType::Value(failure_type) =
                            function.entity(EntityId::Value(*failed)).unwrap().ty
                        else {
                            panic!("checked failure flag must be a Value")
                        };
                        assert_eq!(
                            module.types.get(failure_type.index()),
                            Some(&SsaTypeKind::Boolean)
                        );
                        assert_ne!(when_true.target, when_false.target);
                        // Refine transports live-in slots to block parameters, including
                        // the normal result on the sibling abort edge. Only division /
                        // remainder actually reads the divisor on that abort path, so
                        // the normal sibling also carries it. The literal RHS slot was
                        // formed before the arithmetic result slot (stable slot order).
                        let divisor_live =
                            matches!(operator, Arithmetic::Divide | Arithmetic::Remainder);
                        let expected_args = if divisor_live {
                            vec![EntityId::Value(right), EntityId::Value(*value)]
                        } else {
                            vec![EntityId::Value(*value)]
                        };
                        eprintln!(
                            "closed scalar source={source} op={inst:?} split={split:?} abort-params={:?} normal-params={:?}",
                            function
                                .block(when_true.target)
                                .unwrap()
                                .parameters
                                .iter()
                                .map(|p| (p, function.entity(*p)))
                                .collect::<Vec<_>>(),
                            function
                                .block(when_false.target)
                                .unwrap()
                                .parameters
                                .iter()
                                .map(|p| (p, function.entity(*p)))
                                .collect::<Vec<_>>()
                        );
                        let abort_parameters =
                            exact_transport(function, when_true, &expected_args, *int);
                        let normal_parameters =
                            exact_transport(function, when_false, &expected_args, *int);
                        let normal_result = *normal_parameters
                            .last()
                            .expect("normal transported checked result");
                        let abort_result = *abort_parameters
                            .last()
                            .expect("sibling transported checked result");
                        assert_ne!(normal_result, abort_result);
                        let abort_divisor = if divisor_live {
                            abort_parameters[0]
                        } else {
                            right
                        };
                        continuation = Some((when_false.target, normal_result));
                        final_value = Some(normal_result);
                        let trap = function.block(when_true.target).unwrap();
                        assert!(trap.instructions.is_empty());
                        let term = trap.terminator.as_ref().unwrap();
                        assert_eq!(term.kind, TerminatorKind::Abort);
                        assert_eq!(
                            term.abort,
                            Some(AbortReason::CheckedArithmetic {
                                operator,
                                divisor: abort_divisor
                            })
                        );
                        assert_eq!(term.origin, inst.origin);
                        // The checked result is transported by the existing sibling
                        // liveness policy, but it is never evaluated or returned here.
                        assert!(term.kind.entities().is_empty());
                    }
                    ref operation => {
                        panic!("closed expression introduced an unrelated operation: {operation:?}")
                    }
                }
            }
            assert_eq!(operations.as_slice(), expected);
            let mut returns = 0;
            let mut aborts = 0;
            for block in &function.blocks {
                let term = block.terminator.as_ref().unwrap();
                assert!(!term.kind.entities().contains(input));
                match &term.kind {
                    TerminatorKind::Return { values } => {
                        returns += 1;
                        if let Some((normal, value)) = continuation {
                            assert_eq!(
                                block.id, normal,
                                "normal return is on the final success edge"
                            );
                            assert_eq!(values.as_slice(), &[value]);
                        }
                        assert_eq!(values.as_slice(), &[final_value.expect("actual final Int")]);
                    }
                    TerminatorKind::Abort => aborts += 1,
                    TerminatorKind::Conditional { .. } => {}
                    other => panic!("unexpected closed expression control: {other:?}"),
                }
            }
            assert_eq!(returns, 1);
            assert_eq!(aborts, expected.len());
            crate::ssa::verify::verify_program(&program).expect("actual ordinary Unit SSA");
            crate::llvm::render_verified_program(&program).expect("ordinary LLVM");
        }
    }
    // Retain the exact previously excluded conditional as a positive, not
    // a new substitute negative. Its literal branches have the same proof.
    let (result, routed) = route("fun f(s: String): Int = if (true) 1 else 0");
    assert!(routed);
    let program = result.expect("original conditional routes");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    // Preserve the exact historical two-Shared legal exclusion as a strict
    // positive after its R01 migration. Both incoming loans remain untouched.
    let (result, routed) = route("fun f(s: String, t: String): Int = 1");
    assert!(routed);
    let program = result.expect("exact two Shared scalar literal route");
    let f = program.modules[0]
        .functions
        .iter()
        .find(|row| row.name.contains(".f.d"))
        .unwrap();
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(a), EntityId::Loan(b)] = entry.parameters.as_slice() else {
        panic!("both real Shared formals")
    };
    assert_ne!(a, b);
    for loan in [a, b] {
        assert!(matches!(
            f.entity(EntityId::Loan(*loan)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
    }
    assert_eq!(f.instructions.len(), 1);
    let only = &f.instructions[0];
    assert_eq!(
        only.operation,
        Operation::Constant(ScalarConstant::Integer(1))
    );
    let [EntityId::Value(value)] = only.results.as_slice() else {
        panic!("literal Int")
    };
    assert!(
        matches!(&entry.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*value])
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    // Neighboring signatures/body shapes do not gain the narrow pair gate.
    for source in [
        "fun f(s: String, t: String, u: String): Int = 1",
        "fun f(s: String, t: String): Int = 1 + 0",
        "fun side(): Int { println(\"effect\"); return 1 }\nfun f(s: String): Int = side()",
    ] {
        let (result, routed) = route(source);
        let program = result.expect("adjacent legal ordinary function");
        assert!(!routed, "no broader shared-signature admission: {source}");
        crate::ssa::verify::verify_program(&program).expect("existing route still verifies");
    }
    // An already supported field-read route remains independent and uses the
    // actual loan; it must not receive closed-body treatment.
    let (result, routed) = route("class Token(val n: Int)\nfun f(t: Token): Int = t.n");
    assert!(routed);
    let program = result.unwrap();
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    let [EntityId::Loan(loan)] = f
        .block(f.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("original used Shared formal")
    };
    assert!(f.instructions.iter().any(|inst| matches!(inst.operation,
        Operation::HeapFieldRead { receiver, field: 0 } if receiver == *loan)));
    crate::ssa::verify::verify_program(&program).unwrap();
    let (result, routes) = crate::ssa::refine_subset_tests::routing::routes_from_entry(
        "fun <T> generic(s: String): Int = 1 + 0\nfun entry(): Int = generic<Int>(\"s\")",
        "entry",
    );
    let program = result.expect("original generic adjacent route");
    assert!(
        !routes.iter().any(|r| r.contains(".generic.")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&program).unwrap();
}

/// Bind each exact expected source value to the actual destination block parameter.
/// Neither a same-typed unrelated value nor a carried Shared entry loan is valid.
fn exact_transport(
    function: &Function,
    edge: &Edge,
    expected: &[EntityId],
    int: SsaTypeId,
) -> Vec<ValueId> {
    assert_eq!(edge.arguments.as_slice(), expected);
    let parameters = &function.block(edge.target).unwrap().parameters;
    assert_eq!(parameters.len(), expected.len());
    parameters
        .iter()
        .zip(expected)
        .enumerate()
        .map(|(index, (&parameter, &argument))| {
            let EntityId::Value(value) = parameter else {
                panic!("closed Int edge carries a non-value")
            };
            assert_ne!(parameter, argument);
            let data = function.entity(parameter).unwrap();
            assert_eq!(
                data.definition,
                Definition::BlockParameter {
                    block: edge.target,
                    index
                }
            );
            assert_eq!(data.ty, EntityType::Value(int));
            assert_eq!(function.entity(argument).unwrap().ty, data.ty);
            value
        })
        .collect()
}

#[test]
#[cfg(unix)]
fn closed_scalar_unused_shared_native_return_and_checked_abort() {
    use std::os::unix::process::ExitStatusExt;
    let source = "fun f(s: String): Int = ((2 + 3) * 4) - 1\nfun main(): Unit { val s = \"retained\"; if (f(s) == 19) { println(s) } }";
    let (run, routes) = observe_routing(|| {
        crate::native_tests::emit_link_and_run("closed-shared.ko", source, "main")
    });
    assert!(routes.iter().any(|r| r.contains(".f.d")), "{routes:?}");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"retained\n");
    assert!(run.stderr.is_empty(), "{run:?}");
    for (body, stderr) in [
        ("2147483647 + 1", &b"abort: integer overflow in +\n"[..]),
        ("1 / 0", &b"abort: division by zero\n"[..]),
    ] {
        let source = format!(
            "fun f(s: String): Int = {body}\nfun main(): Unit {{ val s = \"not reached\"; val n = f(s); println(s) }}"
        );
        let (run, routes) = observe_routing(|| {
            crate::native_tests::emit_link_and_run("closed-shared-abort.ko", &source, "main")
        });
        assert!(routes.iter().any(|r| r.contains(".f.d")), "{routes:?}");
        assert_eq!(run.status.signal(), Some(6), "{run:?}");
        assert!(run.stdout.is_empty(), "normal successor executed: {run:?}");
        assert!(run.stderr.starts_with(stderr), "{run:?}");
    }
}
