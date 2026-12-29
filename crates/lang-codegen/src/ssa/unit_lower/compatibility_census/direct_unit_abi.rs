//! Actual ordinary Unit routing of the two historical forced direct-Unit controls.
mod borrow_controls;
mod effectful_condition;
mod empty_borrow_helper;
mod nested_arithmetic_condition;
use super::{UnitSource, observe};
use crate::ssa::{
    model::{
        EntityId, EntityType, Function, LoanKind, Operation, Origin, Program, ScalarConstant,
        SsaTypeKind, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::Expression,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitItemId},
};

fn original(path: &str) -> String {
    let test = include_str!("../../unit_lower_borrow_tests.rs")
        .split_once("fn inout_and_non_root_borrows_remain_atomic_boundaries()")
        .unwrap()
        .1;
    let marker = format!("\"{path}\",");
    let literal = test
        .split_once(&marker)
        .unwrap()
        .1
        .trim_start()
        .strip_prefix('"')
        .unwrap()
        .split_once("\",")
        .unwrap()
        .0;
    // Decode only the exact original line-continuation escape used by the fixture.
    literal.replace("\\n\\\n             ", "\n")
}

fn report_formals(program: &Program, function: &Function) -> Vec<EntityId> {
    let params = function
        .block(function.entry_block().unwrap())
        .unwrap()
        .parameters
        .clone();
    for &parameter in &params {
        let entity = function.entity(parameter).unwrap();
        let ty = entity.ty.semantic_type();
        let kind = program
            .module(ty.module())
            .unwrap()
            .types
            .get(ty.index())
            .unwrap();
        println!(
            "unit-abi-formal\t{}\t{parameter:?}\t{entity:?}\t{kind:?}",
            function.name
        );
    }
    params
}

fn assert_unit_entity(program: &Program, function: &Function, entity: EntityId) {
    let data = function.entity(entity).unwrap();
    let ty = data.ty.semantic_type();
    assert_eq!(
        program.module(ty.module()).unwrap().types.get(ty.index()),
        Some(&SsaTypeKind::Unit),
        "physical parameter/operand must still represent the authored Unit"
    );
}

#[test]
fn original_direct_unit_abi_reports_actual_route_and_argument_identity() {
    for (path, expected, nested) in [
        (
            "test/unit-entry.ko",
            "package test\nfun entry(item: Unit): Int = 0",
            false,
        ),
        (
            "test/unit-call.ko",
            "package test\nfun produce(): Unit {}\nfun ignore(item: Unit): Int = 0\nfun entry(): Int = ignore(produce())",
            true,
        ),
    ] {
        let text = original(path);
        assert_eq!(text, expected, "exact source bytes from the forced test");
        for (layout, analyzed) in [
            ("rooted", UnitSource::analyze_rooted(path, &text)),
            ("memory", UnitSource::analyze(path, &text)),
        ] {
            let unit = analyzed.unwrap_or_else(|error| {
                panic!(
                    "{path} {layout}: original Unit frontend rejected: {:?}",
                    error.report
                )
            });
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text.as_str())
            );
            let entry = unit.declaration("entry", SymbolKind::Function);
            let entry_span = unit.declaration_span(entry);
            let source = unit.names().names().index().source_units()[0].id();
            if nested {
                let expression = |needle| {
                    let [expr] = unit
                        .parsed()
                        .ast()
                        .expressions()
                        .iter()
                        .filter_map(|(id, node)| {
                            (unit.sources().slice(node.span()) == Ok(needle))
                                .then_some(UnitExpressionId::new(source, id))
                        })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("unique authored call {needle}")
                    };
                    expr
                };
                let inner = expression("produce()");
                let outer = expression("ignore(produce())");
                let inner_decl = unit.declaration("produce", SymbolKind::Function);
                let outer_decl = unit.declaration("ignore", SymbolKind::Function);
                let typed = unit.types();
                let unit_ty = typed.types().builtin(BuiltinType::Unit).unwrap();
                let inner_call = typed.call(inner).unwrap();
                let outer_call = typed.call(outer).unwrap();
                assert_eq!(inner_call.target(), UnitCallTarget::Declaration(inner_decl));
                assert_eq!(outer_call.target(), UnitCallTarget::Declaration(outer_decl));
                assert!(inner_call.arguments().is_empty());
                assert_eq!(inner_call.return_type(), unit_ty);
                let [arg] = outer_call.arguments() else {
                    panic!("exact source Unit argument")
                };
                let Expression::Call { arguments, .. } = unit
                    .parsed()
                    .ast()
                    .expressions()
                    .get(outer.expression())
                    .unwrap()
                    .payload()
                else {
                    panic!("authored outer call")
                };
                assert_eq!(arguments.len(), 1);
                assert_eq!(UnitExpressionId::new(source, arguments[0].value), inner);
                assert_eq!((arg.argument_index(), arg.parameter_index()), (0, 0));
                assert_eq!(arg.parameter_type(), unit_ty);
                assert_eq!(arg.mode(), ParameterMode::Borrow);
                let [loan] = unit.ownership().loans() else {
                    panic!("one actual source argument loan");
                };
                assert_eq!(loan.call(), outer);
                assert_eq!(loan.argument(), inner);
                assert_eq!(loan.target(), &UnitLoanTarget::Temporary(inner));
                assert_eq!(
                    loan.kind(),
                    lang_frontend::ownership_checking::LoanKind::Shared
                );
                assert!(unit.ownership().drops().is_empty());
                assert!(unit.ownership().direct_call_loan_ends().is_empty());
                assert!(unit.ownership().call_argument_completed(inner));
                for call in [inner, outer] {
                    assert!(unit.ownership().call_site_was_entered(call));
                    assert_eq!(unit.ownership().call_may_dispatch(call), Some(true));
                }
                println!(
                    "unit-abi-source\t{path}\t{layout}\tinner={inner_call:?}\touter={outer_call:?}\tloans={:?}\tdrops={:?}\tends={:?}",
                    unit.ownership().loans(),
                    unit.ownership().drops(),
                    unit.ownership().direct_call_loan_ends()
                );
            }
            let (lowered, routes) = observe(|| unit.lower_entry(entry));
            let (program, function_id) = lowered.unwrap_or_else(|error| {
                panic!("{path} {layout}: original Unit lowering rejected: {error:?}, {routes:?}")
            });
            verify_program(&program).expect("actual ordinary Unit program verifies");
            crate::llvm::render_verified_program(&program)
                .expect("actual ordinary Unit LLVM verifies");
            let module = program.module(function_id.module()).unwrap();
            let caller = module.function(function_id).unwrap();
            assert_eq!(caller.origin, Origin::Source(entry_span));
            // Bind every emitted source callable to its real declaration, not to a
            // route substring or assumed ABI. Every original callable must now refine.
            for name in if nested {
                vec!["entry", "produce", "ignore"]
            } else {
                vec!["entry"]
            } {
                let decl = unit.declaration(name, SymbolKind::Function);
                let origin = Origin::Source(unit.declaration_span(decl));
                let [function] = module
                    .functions
                    .iter()
                    .filter(|f| f.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual source callable {name}")
                };
                let key = (
                    function.name.clone(),
                    origin.span().start(),
                    origin.span().end(),
                );
                let completed = routes
                    .iter()
                    .filter_map(|(&route, names)| names.contains(&key).then_some(route))
                    .collect::<Vec<_>>();
                assert_eq!(completed.as_slice(), ["refine"], "{path} {layout} {name}");
                let route = completed[0];
                let signature = unit
                    .types()
                    .signatures()
                    .declaration(decl)
                    .and_then(|row| row.callable())
                    .expect("actual source signature");
                let unit_parameter = name == "ignore" || !nested && name == "entry";
                if unit_parameter {
                    let [formal] = signature.parameters() else {
                        panic!("authored single Unit formal")
                    };
                    assert_eq!(
                        Some(formal.ty()),
                        unit.types().types().builtin(BuiltinType::Unit)
                    );
                    let declared = &unit.names().names().index().declarations()[decl.index()];
                    let symbol = formal.symbol().unwrap();
                    assert_eq!(formal.name(), Some("item"));
                    assert_eq!(formal.mode(), ParameterMode::Borrow);
                    assert_eq!(symbol.source_unit(), declared.source_unit());
                    assert_eq!(unit.types().symbol_type(symbol), Some(formal.ty()));
                    assert_eq!(
                        unit.ownership().binding_kind(symbol),
                        Some(OwnershipBindingKind::Shared)
                    );
                    let point = UnitDropPoint::FunctionEntry(UnitItemId::new(
                        declared.source_unit(),
                        declared.root(),
                    ));
                    assert!(
                        !unit
                            .ownership()
                            .drops()
                            .iter()
                            .any(|drop| drop.point() == point
                                || drop.target() == UnitDropTarget::Named(symbol))
                    );
                } else {
                    assert!(signature.parameters().is_empty());
                }
                println!("unit-abi-signature\t{layout}\t{name}\t{signature:?}");
                let params = report_formals(&program, function);
                if unit_parameter {
                    let [input @ EntityId::Loan(_)] = params.as_slice() else {
                        panic!("the observed ABI retains one actual incoming Shared Unit loan")
                    };
                    assert_unit_entity(&program, function, *input);
                    assert!(matches!(
                        function.entity(*input).unwrap().ty,
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            ..
                        }
                    ));
                    let [literal] = function.instructions.as_slice() else {
                        panic!("untouched formal, no synthetic read, cleanup or loan end")
                    };
                    assert!(matches!(
                        literal.operation,
                        Operation::Constant(ScalarConstant::Integer(0))
                    ));
                    assert_eq!(unit.sources().slice(literal.origin.span()), Ok("0"));
                    let [EntityId::Value(value)] = literal.results.as_slice() else {
                        panic!("one literal result")
                    };
                    let [block] = function.blocks.as_slice() else {
                        panic!("one literal body block")
                    };
                    assert!(matches!(&block.terminator.as_ref().unwrap().kind,
                        TerminatorKind::Return { values } if values.as_slice() == [*value]));
                } else {
                    assert!(params.is_empty());
                }
                println!(
                    "unit-abi-default\t{path}\t{layout}\t{name}\t{route}\t{:?}\t{:?}",
                    function.id, origin
                );
                println!(
                    "unit-abi-body\t{}\tblocks={:#?}\tinstructions={:#?}",
                    function.name, function.blocks, function.instructions
                );
            }
            if nested {
                let calls = caller
                    .instructions
                    .iter()
                    .enumerate()
                    .filter_map(|(at, inst)| match &inst.operation {
                        Operation::DirectCall {
                            callee,
                            receiver,
                            arguments,
                        } => Some((at, inst, *callee, receiver, arguments)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let [
                    (produce_at, produce, inner, receiver, prefix),
                    (ignore_at, ignore, outer, outer_receiver, args),
                ] = calls.as_slice()
                else {
                    panic!("both source calls must actually dispatch: {calls:?}")
                };
                assert!(produce_at < ignore_at && receiver.is_none() && outer_receiver.is_none());
                assert!(prefix.is_empty() && produce.results.is_empty());
                let inner_decl = unit.declaration("produce", SymbolKind::Function);
                let outer_decl = unit.declaration("ignore", SymbolKind::Function);
                let inner_fn = module.function(*inner).unwrap();
                let outer_fn = module.function(*outer).unwrap();
                assert_eq!(
                    inner_fn.origin,
                    Origin::Source(unit.declaration_span(inner_decl))
                );
                assert_eq!(
                    outer_fn.origin,
                    Origin::Source(unit.declaration_span(outer_decl))
                );
                assert_eq!(unit.sources().slice(produce.origin.span()), Ok("produce()"));
                assert_eq!(
                    unit.sources().slice(ignore.origin.span()),
                    Ok("ignore(produce())")
                );
                let formals = outer_fn
                    .block(outer_fn.entry_block().unwrap())
                    .unwrap()
                    .parameters
                    .as_slice();
                let [arg @ EntityId::Loan(loan)] = args.as_slice() else {
                    panic!("one actual caller Shared Unit operand")
                };
                let [formal @ EntityId::Loan(_)] = formals else {
                    panic!("one actual callee Shared Unit formal")
                };
                assert_unit_entity(&program, caller, *arg);
                assert_eq!(
                    caller.entity(*arg).unwrap().ty,
                    outer_fn.entity(*formal).unwrap().ty
                );
                let definition = |entity| {
                    let [(index, inst)] = caller
                        .instructions
                        .iter()
                        .enumerate()
                        .filter(|(_, inst)| inst.results.contains(&entity))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual definition of {entity:?}")
                    };
                    assert_eq!(unit.sources().slice(inst.origin.span()), Ok("produce()"));
                    (index, inst)
                };
                let (borrow_at, borrow) = definition(*arg);
                let Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } = borrow.operation
                else {
                    panic!("actual Shared argument acquisition")
                };
                let (root_at, root) = definition(EntityId::Place(place));
                let Operation::RootPlace { owner } = root.operation else {
                    panic!("actual temporary Unit root")
                };
                let (constant_at, constant) = definition(EntityId::Value(owner));
                assert!(matches!(
                    constant.operation,
                    Operation::Constant(ScalarConstant::Unit)
                ));
                assert_unit_entity(&program, caller, EntityId::Value(owner));
                assert!(
                    produce_at < &constant_at
                        && constant_at < root_at
                        && root_at < borrow_at
                        && &borrow_at < ignore_at
                );
                let [ending] = caller.instructions.iter().enumerate().filter_map(|(at, inst)|
                    matches!(inst.operation, Operation::BorrowEnd { loan: ended } if ended == *loan).then_some(at))
                    .collect::<Vec<_>>()[..] else { panic!("one actual caller loan end") };
                assert!(*ignore_at < ending);
                assert_eq!(
                    unit.sources()
                        .slice(caller.instructions[ending].origin.span()),
                    Ok("ignore(produce())")
                );
                assert!(
                    caller
                        .instructions
                        .iter()
                        .all(|inst| !matches!(inst.operation, Operation::Drop { .. }))
                );
                let [EntityId::Value(returned)] = ignore.results.as_slice() else {
                    panic!("one Int result of actual ignore")
                };
                let returns = caller
                    .blocks
                    .iter()
                    .filter_map(|block| {
                        let TerminatorKind::Return { values } = &block.terminator.as_ref()?.kind
                        else {
                            return None;
                        };
                        Some(values)
                    })
                    .collect::<Vec<_>>();
                assert!(matches!(returns.as_slice(), [values] if values.as_slice() == [*returned]));
            }
            // This strict proof covers only these two ordinary Unit shapes. The
            // original forced positive and rejection fixtures remain unchanged.
        }
    }
    assert_closed_unit_literal_condition_routes();
}

/// Preserve the exact ordinary fixture and its untouched Shared Unit ABI.
/// A computed/effectful condition remains outside the closed proof.
fn assert_closed_unit_literal_condition_routes() {
    let path = "test/unit-condition.ko";
    let original = "package test\nfun entry(item: Unit): Int = if (true) 0 else 1";
    let inverse = original.replace("if (true)", "if (false)");
    let arithmetic = original.replace("if (true) 0 else 1", "if (false) 1 + 2 else 4 - 3");
    let computed = original.replace("if (true)", "if (1 == 1)");
    let unequal = original.replace("if (true)", "if (1 == 2)");
    let nested = original.replace("if (true)", "if (1 + 0 == 1)");
    let nested_unequal = original.replace("if (true)", "if (1 + 0 == 2)");
    let nested_twice = original.replace("if (true)", "if (1 + 0 + 0 == 1)");
    let nested_twice_unequal = nested_twice.replace("== 1", "== 2");
    let nested_thrice = original.replace("if (true)", "if (1 + 0 + 0 + 0 == 1)");
    let nested_right_tree = original.replace("if (true)", "if (1 + (0 + 0) == 1)");
    let nested_call = format!(
        "package test\nfun zero(): Int = 0\n{}",
        original
            .replace("if (true)", "if (1 + zero() == 1)")
            .split_once("\n")
            .unwrap()
            .1
    );
    let nested_twice_call = nested_call.replace("1 + zero()", "1 + 0 + zero()");
    let effectful = "package test\nfun choose(): Boolean { println(\"choose\"); return true }\nfun entry(item: Unit): Int = if (choose()) 0 else 1";
    let effectful_false = effectful.replace("return true", "return false");
    let extra_output = effectful.replace("return true", "println(\"again\"); return true");
    let extra_output_false = extra_output.replace("return true", "return false");
    let third_output = extra_output.replace("return true", "println(\"third\"); return true");
    let third_output_false = third_output.replace("return true", "return false");
    let fourth_output = third_output.replace("return true", "println(\"fourth\"); return true");
    let nonliteral_output = extra_output.replace(r#"println("again")"#, r#"println("again${1}")"#);
    let third_nonliteral = third_output.replace(r#"println("third")"#, r#"println("third${1}")"#);
    let third_effectful = third_output
        .replace(
            "fun choose()",
            "fun report(): Unit { println(\"third\") }\nfun choose()",
        )
        .replace(r#"println("third"); return true"#, "report(); return true");

    for (text, route, selected, checked) in [
        (original, "refine", Some((true, 0)), false),
        (inverse.as_str(), "refine", Some((false, 1)), false),
        (arithmetic.as_str(), "refine", None, true),
        (computed.as_str(), "refine", None, false),
        (unequal.as_str(), "refine", None, false),
        (nested.as_str(), "refine", None, false),
        (nested_unequal.as_str(), "refine", None, false),
        (nested_twice.as_str(), "refine", None, false),
        (nested_twice_unequal.as_str(), "refine", None, false),
        (nested_thrice.as_str(), "compatibility", None, false),
        (nested_right_tree.as_str(), "compatibility", None, false),
        (nested_twice_call.as_str(), "compatibility", None, false),
        (nested_call.as_str(), "compatibility", None, false),
        (effectful, "refine", None, false),
        (effectful_false.as_str(), "refine", None, false),
        (extra_output.as_str(), "refine", None, false),
        (extra_output_false.as_str(), "refine", None, false),
        (third_output.as_str(), "refine", None, false),
        (third_output_false.as_str(), "refine", None, false),
        (fourth_output.as_str(), "compatibility", None, false),
        (nonliteral_output.as_str(), "compatibility", None, false),
        (third_nonliteral.as_str(), "compatibility", None, false),
        (third_effectful.as_str(), "compatibility", None, false),
    ] {
        for (layout, unit) in [
            ("rooted", UnitSource::analyze_rooted(path, text)),
            ("memory", UnitSource::analyze(path, text)),
        ] {
            let unit = unit.unwrap_or_else(|error| panic!("{:?}", error.report));
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text)
            );
            let declaration = unit.declaration("entry", SymbolKind::Function);
            let origin = Origin::Source(unit.declaration_span(declaration));
            // Observe the first admission boundary during the existing ordinary
            // lowering of these two historical controls, not a second or forced
            // lowering. Preserve the strict route/ABI assertions below.
            let equality = if text == computed {
                Some(1)
            } else if text == unequal {
                Some(2)
            } else {
                None
            };
            let effectful_value = if text == effectful {
                Some((true, &["choose"][..]))
            } else if text == effectful_false {
                Some((false, &["choose"][..]))
            } else if text == extra_output {
                Some((true, &["choose", "again"][..]))
            } else if text == extra_output_false {
                Some((false, &["choose", "again"][..]))
            } else if text == third_output {
                Some((true, &["choose", "again", "third"][..]))
            } else if text == third_output_false {
                Some((false, &["choose", "again", "third"][..]))
            } else {
                None
            };
            let nested_right = if text == nested || text == nested_twice {
                Some(1)
            } else if text == nested_unequal || text == nested_twice_unequal {
                Some(2)
            } else {
                None
            };
            let control = route == "compatibility"
                || equality.is_some()
                || effectful_value.is_some()
                || nested_right.is_some();
            let (lowered, routes) = if control {
                let source = unit.names().names().index().source_units()[0].id();
                let ast = unit.parsed().ast();
                let scope = origin.span();
                let [(if_id, condition)] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        let span = node.span();
                        let Expression::If { condition, .. } = *node.payload() else {
                            return None;
                        };
                        (span.source_id() == scope.source_id()
                            && scope.start() <= span.start()
                            && span.end() <= scope.end())
                        .then_some((id, condition))
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one authored ordinary If in the exact entry");
                };
                let if_id = UnitExpressionId::new(source, if_id);
                let condition_id = UnitExpressionId::new(source, condition);
                let condition_node = ast.expressions().get(condition).unwrap();
                let typed = unit.types();
                let owned = unit.ownership();
                assert_eq!(
                    typed.expression_type(condition_id),
                    typed.types().builtin(BuiltinType::Boolean)
                );
                assert_eq!(
                    unit.sources().slice(condition_node.span()),
                    Ok(if text == computed {
                        "1 == 1"
                    } else if text == unequal {
                        "1 == 2"
                    } else if text == nested {
                        "1 + 0 == 1"
                    } else if text == nested_unequal {
                        "1 + 0 == 2"
                    } else if text == nested_twice {
                        "1 + 0 + 0 == 1"
                    } else if text == nested_twice_unequal {
                        "1 + 0 + 0 == 2"
                    } else if text == nested_thrice {
                        "1 + 0 + 0 + 0 == 1"
                    } else if text == nested_right_tree {
                        "1 + (0 + 0) == 1"
                    } else if text == nested_twice_call {
                        "1 + 0 + zero() == 1"
                    } else if text == nested_call {
                        "1 + zero() == 1"
                    } else {
                        "choose()"
                    })
                );
                println!(
                    "unit-abi-condition-control layout={layout} source={scope:?} if={if_id:?} condition={condition_id:?} span={:?} ast={:?} typed={:?} call={:?} boolean-outcomes={:?} if-outcomes={:?} dispatch={:?} deferred={:?}",
                    condition_node.span(),
                    condition_node.payload(),
                    typed.expression_type(condition_id),
                    typed.call(condition_id),
                    typed.ordinary_boolean_outcomes(condition_id),
                    typed.syntactic_if_outcomes(if_id),
                    owned.call_may_dispatch(condition_id),
                    owned.deferred()
                );
                let (result, visited) =
                    crate::ssa::refine::route_gate_trace::observe_partial(&[scope], || {
                        observe(|| unit.lower_entry(declaration))
                    });
                assert!(visited, "actual ordinary entry gate must be observed");
                result
            } else {
                observe(|| unit.lower_entry(declaration))
            };
            let (mut program, entry) = lowered.expect("ordinary conditional must lower");
            let function = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            assert_eq!(function.origin, origin);
            let key = (
                function.name.clone(),
                origin.span().start(),
                origin.span().end(),
            );
            let completed = routes
                .iter()
                .filter_map(|(&path, names)| names.contains(&key).then_some(path))
                .collect::<Vec<_>>();
            assert_eq!(completed.as_slice(), [route], "{routes:?}: {text}");
            let params = report_formals(&program, function);
            let [input @ EntityId::Loan(_)] = params.as_slice() else {
                panic!("real Shared Unit formal")
            };
            assert_unit_entity(&program, function, *input);
            assert!(matches!(
                function.entity(*input).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                }
            ));
            assert!(function.instructions.iter().all(|inst| !matches!(
                inst.operation,
                Operation::Drop { .. } | Operation::BorrowEnd { .. }
            )));
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            if control {
                println!(
                    "unit-abi-condition-control layout={layout} actual-SSA-LLVM-verified entry={entry:?} source={:?} route={completed:?}",
                    function.origin
                );
                for (ordinal, inst) in function.instructions.iter().enumerate() {
                    println!(
                        "unit-abi-condition-control inst={ordinal} block={:?} origin={:?} operation={:?} results={:?}",
                        inst.block, inst.origin, inst.operation, inst.results
                    );
                }
                for (ordinal, block) in function.blocks.iter().enumerate() {
                    println!(
                        "unit-abi-condition-control block={ordinal} params={:?} terminator={:?}",
                        block.parameters, block.terminator
                    );
                }
            }

            if let Some(right) = equality {
                assert_computed_unit_equality(&unit, function, right);
            }
            if let Some((value, outputs)) = effectful_value {
                let callee = effectful_condition::assert_effectful_unit_condition(
                    &unit, &program, function, value, outputs,
                );
                let callee = program
                    .module(callee.module())
                    .unwrap()
                    .function(callee)
                    .unwrap();
                let callee_span = callee.origin.span();
                let key = (callee.name.clone(), callee_span.start(), callee_span.end());
                assert_eq!(
                    routes
                        .iter()
                        .filter_map(|(&route, names)| names.contains(&key).then_some(route))
                        .collect::<Vec<_>>(),
                    ["refine"],
                    "actual independent Boolean helper route"
                );
            }
            if let Some((condition, expected)) = selected {
                let [literal] = function
                    .instructions
                    .iter()
                    .filter(|inst| {
                        matches!(
                            inst.operation,
                            Operation::Constant(ScalarConstant::Boolean(_))
                        )
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual literal Boolean condition")
                };
                assert_eq!(
                    literal.operation,
                    Operation::Constant(ScalarConstant::Boolean(condition))
                );
                assert_eq!(
                    unit.sources().slice(literal.origin.span()),
                    Ok(if condition { "true" } else { "false" })
                );
                let [EntityId::Value(predicate)] = literal.results.as_slice() else {
                    panic!("actual condition value")
                };
                let TerminatorKind::Conditional {
                    condition: actual,
                    when_true,
                    when_false,
                } = &function
                    .block(literal.block)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind
                else {
                    panic!("real ordinary If retains the structural branch")
                };
                assert_eq!(*actual, *predicate);
                assert_ne!(when_true.target, when_false.target);
                assert_selected_literal_return(function, expected);
            }
            if checked {
                let arithmetic: Vec<_> = function
                    .instructions
                    .iter()
                    .filter(|inst| matches!(inst.operation, Operation::CheckedArithmetic { .. }))
                    .map(|inst| unit.sources().slice(inst.origin.span()).unwrap())
                    .collect();
                assert_eq!(arithmetic.len(), 2, "both source arithmetic tails remain");
                assert!(arithmetic.contains(&"1 + 2"));
                assert!(arithmetic.contains(&"4 - 3"));
            }
            if let Some(right) = nested_right {
                nested_arithmetic_condition::assert_nested_unit_arithmetic(
                    &unit,
                    &mut program,
                    entry,
                    right,
                );
            }
        }
    }
}

/// Strict independent physical proof of authored equality and both actual
/// CFG returns. Neither identical operand types nor a constant-selected
/// assertion can accept reversed source arms or an unrelated predicate.
fn assert_computed_unit_equality(unit: &UnitSource, function: &Function, right: i128) {
    use crate::ssa::model::ComparisonOperator;
    let ast = unit.parsed().ast();
    let source = function.origin.span();
    let [(if_node, condition, then_branch, else_branch)] = ast
        .expressions()
        .iter()
        .filter_map(|(_, node)| match *node.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            } if node.span().source_id() == source.source_id()
                && source.start() <= node.span().start()
                && node.span().end() <= source.end() =>
            {
                Some((node, condition, then_branch, else_branch))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored If")
    };
    let predicate_node = ast.expressions().get(condition).unwrap();
    let Expression::Binary {
        left,
        right: right_node,
        ..
    } = *predicate_node.payload()
    else {
        panic!("authored equality");
    };
    let [compare] = function
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::Compare { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual comparison")
    };
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left: actual_left,
        right: actual_right,
    } = compare.operation
    else {
        panic!("actual equality")
    };
    assert_eq!(compare.origin, Origin::Source(predicate_node.span()));
    assert_ne!(actual_left, actual_right);
    for (value, operand, integer) in [(actual_left, left, 1), (actual_right, right_node, right)] {
        let [producer] = function
            .instructions
            .iter()
            .filter(|inst| inst.results.contains(&EntityId::Value(value)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual operand producer")
        };
        assert_eq!(
            producer.operation,
            Operation::Constant(ScalarConstant::Integer(integer))
        );
        assert_eq!(
            producer.origin,
            Origin::Source(ast.expressions().get(operand).unwrap().span())
        );
        assert_eq!(producer.block, compare.block);
    }
    let [EntityId::Value(predicate)] = compare.results.as_slice() else {
        panic!("one Boolean result")
    };
    assert_eq!(Some(compare.block), function.entry_block());
    assert_unit_condition_arms(
        unit,
        function,
        (if_node.span(), then_branch, else_branch),
        *predicate,
        3,
    );
}

fn assert_unit_condition_arms(
    unit: &UnitSource,
    function: &Function,
    (scope, then_branch, else_branch): (
        lang_frontend::source::Span,
        lang_frontend::ast::StatementId,
        lang_frontend::ast::StatementId,
    ),
    predicate: crate::ssa::model::ValueId,
    header_len: usize,
) {
    let ast = unit.parsed().ast();
    let block = function.block(function.entry_block().unwrap()).unwrap();
    assert_eq!(block.instructions.len(), header_len);
    let terminator = block.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &terminator.kind
    else {
        panic!("actual conditional")
    };
    assert_eq!(*actual, predicate);
    assert_eq!(terminator.origin, Origin::Source(scope));
    assert_ne!(when_true.target, when_false.target);
    for (edge, statement, integer) in [(when_true, then_branch, 0), (when_false, else_branch, 1)] {
        let arm = function.block(edge.target).unwrap();
        let [instruction] = arm.instructions.as_slice() else {
            panic!("one actual arm literal")
        };
        let row = function.instruction(*instruction).unwrap();
        assert_eq!(
            row.operation,
            Operation::Constant(ScalarConstant::Integer(integer))
        );
        assert_eq!(
            row.origin,
            Origin::Source(ast.statements().get(statement).unwrap().span())
        );
        let [result @ EntityId::Value(value)] = row.results.as_slice() else {
            panic!("actual arm result")
        };
        match &arm.terminator.as_ref().unwrap().kind {
            TerminatorKind::Return { values } => assert_eq!(values.as_slice(), [*value]),
            TerminatorKind::Branch(join) => {
                let target = function.block(join.target).unwrap();
                assert!(target.instructions.is_empty());
                let [position] = join
                    .arguments
                    .iter()
                    .enumerate()
                    .filter_map(|(i, arg)| (arg == result).then_some(i))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("actual literal flows once to the return join");
                };
                let EntityId::Value(returned) = target.parameters[position] else {
                    panic!("actual returned join value");
                };
                assert!(
                    matches!(&target.terminator.as_ref().unwrap().kind, TerminatorKind::Return {values} if values.as_slice() == [returned])
                );
            }
            other => panic!("unexpected actual arm exit {other:?}"),
        }
    }
    assert_eq!(
        function.instructions.len(),
        header_len + 2,
        "no extra effects"
    );
}

/// Follow only the actual Boolean-selected edge, forwarding emitted block
/// arguments. These literal-only witnesses require no arithmetic evaluator.
pub(super) fn assert_selected_literal_return(function: &Function, expected: i128) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut values = BTreeMap::<EntityId, ScalarConstant>::new();
    let mut visited = BTreeSet::new();
    let mut current = function.entry_block().unwrap();
    loop {
        assert!(visited.insert(current), "literal If cannot cycle");
        let block = function.block(current).unwrap();
        for &id in &block.instructions {
            let inst = function.instruction(id).unwrap();
            let Operation::Constant(constant) = &inst.operation else {
                panic!("unexpected work in closed literal If: {inst:?}")
            };
            let [result @ EntityId::Value(_)] = inst.results.as_slice() else {
                panic!("exactly one literal result")
            };
            values.insert(*result, constant.clone());
        }
        let edge = match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => match values.get(&EntityId::Value(*condition)).unwrap() {
                ScalarConstant::Boolean(true) => when_true,
                ScalarConstant::Boolean(false) => when_false,
                other => panic!("actual Boolean predicate expected, got {other:?}"),
            },
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Return { values: returned } => {
                let [value] = returned.as_slice() else {
                    panic!("one actual Int return")
                };
                assert_eq!(
                    values.get(&EntityId::Value(*value)),
                    Some(&ScalarConstant::Integer(expected))
                );
                return;
            }
            other => panic!("unexpected literal If control {other:?}"),
        };
        let target = function.block(edge.target).unwrap();
        assert_eq!(target.parameters.len(), edge.arguments.len());
        let incoming: Vec<_> = edge
            .arguments
            .iter()
            .map(|arg| values.get(arg).cloned())
            .collect();
        for (&parameter, value) in target.parameters.iter().zip(incoming) {
            if let Some(value) = value {
                values.insert(parameter, value);
            } else {
                values.remove(&parameter);
            }
        }
        current = edge.target;
    }
}
