//! Actual ordinary Unit routing of the two historical forced direct-Unit controls.
mod borrow_controls;
mod empty_borrow_helper;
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
    let effectful = "package test\nfun choose(): Boolean { println(\"choose\"); return true }\nfun entry(item: Unit): Int = if (choose()) 0 else 1";
    for (text, route, selected, checked) in [
        (original, "refine", Some((true, 0)), false),
        (inverse.as_str(), "refine", Some((false, 1)), false),
        (arithmetic.as_str(), "refine", None, true),
        (computed.as_str(), "compatibility", None, false),
        (effectful, "compatibility", None, false),
    ] {
        for unit in [
            UnitSource::analyze_rooted(path, text),
            UnitSource::analyze(path, text),
        ] {
            let unit = unit.unwrap_or_else(|error| panic!("{:?}", error.report));
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text)
            );
            let declaration = unit.declaration("entry", SymbolKind::Function);
            let origin = Origin::Source(unit.declaration_span(declaration));
            let (lowered, routes) = observe(|| unit.lower_entry(declaration));
            let (program, entry) = lowered.expect("ordinary conditional must lower");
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
        }
    }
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
