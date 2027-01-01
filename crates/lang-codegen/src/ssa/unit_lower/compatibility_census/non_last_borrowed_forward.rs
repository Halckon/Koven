//! RCB07 original lexical non-last callback forwarding and actual private loan identity.
use super::{SymbolKind, UnitSource, generated_routes, observe};
use crate::ssa::model::{
    EntityId, EntityType, Function, FunctionId, Instruction, LoanKind, Operation, Origin,
    ScalarConstant, SsaTypeKind,
};
use lang_frontend::{
    ownership_checking::{LoanKind as CheckedLoanKind, UnitClosureCaptureSource, UnitLoanTarget},
    parser::Expression,
    type_checking::{BuiltinType, UnitCallTarget, UnitCallableTarget, UnitExpressionId},
};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/generic_mutating_callback.rs"
));

fn source() -> &'static str {
    let marker = "fn forwarded_callback_before_other_arguments_is_supported() {";
    assert_eq!(CLI.matches(marker).count(), 1);
    let raw = CLI
        .split_once(marker)
        .unwrap()
        .1
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.len(), 299);
    assert_eq!(&raw[162..178], "helper(step, xs)");
    assert_eq!(raw.find("{ x -> calls = calls + 1;"), Some(241));
    raw
}

fn forward_witness(worker: &Function, hop: FunctionId) -> Option<(usize, EntityId)> {
    let [entry] = worker.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(xs), EntityId::Loan(capture)] = entry.parameters.as_slice() else {
        return None;
    };
    if !matches!(
        worker.entity(EntityId::Loan(*xs))?.ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ) || !matches!(
        worker.entity(EntityId::Loan(*capture))?.ty,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        }
    ) {
        return None;
    }
    let [reborrow, call, end] = worker.instructions.as_slice() else {
        return None;
    };
    if reborrow.operation != (Operation::SharedReborrow { source: *xs }) {
        return None;
    }
    let [EntityId::Loan(child)] = reborrow.results.as_slice() else {
        return None;
    };
    if call.operation
        != (Operation::DirectCall {
            callee: hop,
            receiver: None,
            arguments: vec![EntityId::Loan(*capture), EntityId::Loan(*child)],
        })
        || end.operation != (Operation::BorrowEnd { loan: *child })
    {
        return None;
    }
    let [EntityId::Value(result)] = call.results.as_slice() else {
        return None;
    };
    if !matches!(&entry.terminator.as_ref()?.kind,crate::ssa::model::TerminatorKind::Return{values}
        if values.as_slice()==[*result])
    {
        return None;
    }
    let [a, b, c] = entry.instructions.as_slice() else {
        return None;
    };
    if a.index() != 0 || b.index() != 1 || c.index() != 2 {
        return None;
    }
    Some((b.index(), EntityId::Loan(*xs)))
}

// Dense, exact physical producer: no type-only search.
fn produced(function: &Function, entity: EntityId) -> Option<&Instruction> {
    let mut rows = function
        .instructions
        .iter()
        .filter(|row| row.results.contains(&entity));
    let row = rows.next()?;
    rows.next().is_none().then_some(row)
}

fn root_loan(function: &Function, loan: EntityId, kind: LoanKind) -> Option<&Instruction> {
    let borrow = produced(function, loan)?;
    let Operation::BorrowBegin { place, kind: held } = borrow.operation else {
        return None;
    };
    let make = produced(function, EntityId::Place(place))?;
    let Operation::RootPlace { owner } = make.operation else {
        return None;
    };
    if held != kind || make.block != borrow.block || make.id.index() >= borrow.id.index() {
        return None;
    }
    produced(function, EntityId::Value(owner))
}

fn literal_list(function: &Function, list: EntityId, unit: &UnitSource) -> Option<usize> {
    let construct = root_loan(function, list, LoanKind::Shared)?;
    let Operation::ContainerConstruct { elements, .. } = &construct.operation else {
        return None;
    };
    let [first, second] = elements.as_slice() else {
        return None;
    };
    if unit.sources().slice(construct.origin.span()) != Ok("listOf(1, 2)") {
        return None;
    }
    for (value, expected, offset) in [(*first, 1, 7), (*second, 2, 10)] {
        let literal = produced(function, EntityId::Value(value))?;
        let span = literal.origin.span();
        if literal.operation != Operation::Constant(ScalarConstant::Integer(expected))
            || span.start() != construct.origin.span().start() + offset
            || span.end() != span.start() + 1
            || span.source_id() != construct.origin.span().source_id()
            || literal.block != construct.block
            || literal.id.index() >= construct.id.index()
        {
            return None;
        }
    }
    Some(construct.id.index())
}

#[test]
#[ignore = "RCB07 exact original two-layout actual source / private SSA witness"]
fn non_last_callback_forward_uses_actual_incoming_suffix_and_hidden_capture_once() {
    check(source(), BuiltinType::Int, &[true, false]);
}

// TM06a: keep the original function bodies, hidden capture, callback
// parameter and List<Int> suffix; only change the Copyable result/accumulator.
fn adapted(result: &str, zero: &str, convert: &str) -> String {
    let raw = source();
    assert_eq!(raw.matches("step: (Int) -> Int").count(), 2);
    assert_eq!(raw.matches("): Int").count(), 2);
    assert_eq!(raw.matches("var t = 0;").count(), 1);
    assert_eq!(raw.matches("; x };").count(), 1);
    raw.replace("step: (Int) -> Int", &format!("step: (Int) -> {result}"))
        .replace("): Int", &format!("): {result}"))
        .replace("var t = 0;", &format!("var t = {zero};"))
        .replace("; x };", &format!("; x.{convert}() }};"))
}

fn result_kind(expected: BuiltinType) -> SsaTypeKind {
    match expected {
        BuiltinType::Int => SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        },
        BuiltinType::Long => SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        },
        BuiltinType::Float => SsaTypeKind::Float32,
        _ => panic!("only the three Copyable numeric cases"),
    }
}

#[test]
#[ignore = "TM06a strict ordinary memory Long return probe"]
fn tm06a_long_memory() {
    check(
        &adapted("Long", "0L", "toLong"),
        BuiltinType::Long,
        &[false],
    );
}

#[test]
#[ignore = "TM06a strict rooted Project Long return probe"]
fn tm06a_long_project() {
    check(&adapted("Long", "0L", "toLong"), BuiltinType::Long, &[true]);
}

#[test]
#[ignore = "TM06a strict ordinary memory Float return probe"]
fn tm06a_float_memory() {
    check(
        &adapted("Float", "0.0f", "toFloat"),
        BuiltinType::Float,
        &[false],
    );
}

#[test]
#[ignore = "TM06a strict rooted Project Float return probe"]
fn tm06a_float_project() {
    check(
        &adapted("Float", "0.0f", "toFloat"),
        BuiltinType::Float,
        &[true],
    );
}

fn check(raw: &str, expected: BuiltinType, layouts: &[bool]) {
    check_with_names(raw, expected, layouts, false);
}

#[test]
#[ignore = "TM06a exact renamed numeric callback and suffix aliases"]
fn tm06a_renamed_numeric_forward_both_layouts() {
    for (result, zero, convert, expected) in [
        ("Long", "0L", "toLong", BuiltinType::Long),
        ("Float", "0.0f", "toFloat", BuiltinType::Float),
    ] {
        let raw = adapted(result, zero, convert)
            .replace("helper", "collectSum")
            .replace("outer", "relaySum")
            .replace("step", "convert")
            .replace("xs", "items");
        check_with_names(&raw, expected, &[false, true], true);
    }
}

fn check_with_names(raw: &str, expected: BuiltinType, layouts: &[bool], renamed: bool) {
    let (helper_name, outer_name, callback_name, list_name) = if renamed {
        ("collectSum", "relaySum", "convert", "items")
    } else {
        ("helper", "outer", "step", "xs")
    };
    let relay_spelling = format!("{helper_name}({callback_name}, {list_name})");
    let invoke_spelling = format!("{callback_name}(x)");
    let loop_spelling = format!("for (x in {list_name})");
    let lambda_marker = "{ x -> calls = calls + 1;";
    assert_eq!(raw.matches(lambda_marker).count(), 1);
    let lambda_start = raw.find(lambda_marker).unwrap();
    for &project in layouts {
        println!("RCB07/TM06a {expected:?} project={project}: actual frontend");
        let unit = if project {
            UnitSource::analyze_rooted("non-last.ko", raw)
        } else {
            UnitSource::analyze("non-last.ko", raw)
        }
        .expect("legal same-contract source");
        unit.assert_frontend_clean();
        let names = unit.names().names();
        let source = names.index().source_units()[0].id();
        let ast = unit.parsed().ast();
        let [site] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (unit.sources().slice(node.span()) == Ok(relay_spelling.as_str()))
                    .then_some(UnitExpressionId::new(source, id))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact forwarding call");
        };
        let call = unit.types().call(site).unwrap();
        let helper = unit.declaration(helper_name, SymbolKind::Function);
        let outer = unit.declaration(outer_name, SymbolKind::Function);
        let main = unit.declaration("main", SymbolKind::Function);
        assert_eq!(call.target(), UnitCallTarget::Declaration(helper));
        let expected_type = unit.types().types().builtin(expected).unwrap();
        assert_eq!(call.return_type(), expected_type);
        let [a, b] = call.arguments() else {
            panic!("both exact arguments");
        };
        assert_eq!(
            (
                a.argument_index(),
                a.parameter_index(),
                b.argument_index(),
                b.parameter_index()
            ),
            (0, 0, 1, 1)
        );
        let Expression::Call { arguments, .. } =
            ast.expressions().get(site.expression()).unwrap().payload()
        else {
            panic!("actual call");
        };
        let owned = unit.ownership();
        let sig = unit
            .types()
            .signatures()
            .declaration(outer)
            .unwrap()
            .callable()
            .unwrap();
        assert_eq!(sig.return_type(), expected_type);
        let roots = [
            sig.parameters()[1].symbol().unwrap(),
            sig.parameters()[0].symbol().unwrap(),
        ];
        println!(
            "RCB07 real typed {call:?} roots={roots:?} contracts={:?} loans={:?} ends={:?} drops={:?}",
            owned
                .call_argument_contracts()
                .iter()
                .filter(|row| row.call() == site)
                .collect::<Vec<_>>(),
            owned
                .loans()
                .iter()
                .filter(|row| row.call() == site)
                .collect::<Vec<_>>(),
            owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == site)
                .collect::<Vec<_>>(),
            owned
                .drops()
                .iter()
                .filter(|row| row.point()
                    == lang_frontend::ownership_checking::UnitDropPoint::CallReturn(site))
                .collect::<Vec<_>>()
        );
        for (arg, root) in arguments.iter().zip(roots) {
            let operand = UnitExpressionId::new(source, arg.value);
            let [loan] = owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == site && loan.argument() == operand)
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual unique incoming Shared argument");
            };
            assert_eq!(loan.kind(), CheckedLoanKind::Shared);
            assert!(
                matches!(loan.target(),UnitLoanTarget::Place(place) if place.root()==root&&place.is_root())
            );
            assert!(owned.call_argument_completed(operand));
        }
        assert_eq!(owned.call_may_dispatch(site), Some(true));
        assert_eq!(
            owned
                .call_argument_contracts()
                .iter()
                .filter(|fact| fact.call() == site)
                .count(),
            2
        );
        assert!(
            owned
                .direct_call_loan_ends()
                .iter()
                .all(|fact| fact.loan().call() != site)
        );
        println!(
            "RCB07 actual source {site:?} roots={roots:?} loans={:?}",
            owned
                .loans()
                .iter()
                .filter(|row| row.call() == site)
                .collect::<Vec<_>>()
        );
        let [(formation, lambda_span)] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (matches!(node.payload(), Expression::Lambda { .. })
                    && node.span().start() == lambda_start)
                    .then_some((UnitExpressionId::new(source, id), node.span()))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact caller lambda");
        };
        let [capture_fact] = owned
            .captures()
            .iter()
            .filter(|row| row.lambda() == formation)
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique authored capture");
        };
        let UnitClosureCaptureSource::Symbol(captured) = capture_fact.source() else {
            panic!("authored local");
        };
        assert_eq!(capture_fact.borrow_kind(), Some(CheckedLoanKind::Exclusive));
        assert_eq!(captured.source_unit(), source);
        let declaration =
            &names.source_units()[source.index()].resolution().symbols()[captured.symbol().index()];
        assert_eq!(unit.sources().slice(declaration.span()), Ok("calls"));
        assert_eq!(
            declaration.span().start(),
            raw.find("var calls = 0").unwrap() + 4
        );
        assert_eq!(
            unit.sources().slice(capture_fact.reference_span()),
            Ok("calls")
        );
        let ((lowered, routes), generated) = if expected == BuiltinType::Int {
            // Preserve the original Int control's exact lowering invocation.
            generated_routes::observe(|| observe(|| unit.lower_entry(main)))
        } else {
            let outer_calls = unit
                .types()
                .calls()
                .iter()
                .filter(|call| call.target() == UnitCallTarget::Declaration(outer))
                .collect::<Vec<_>>();
            let [outer_call] = outer_calls.as_slice() else {
                panic!("one actual outer call");
            };
            let outer_call = outer_call.expression();
            assert_eq!(outer_call.source_unit(), source);
            let outer_span = ast
                .expressions()
                .get(outer_call.expression())
                .unwrap()
                .span();
            assert!(
                outer_span.start() <= lambda_span.start() && lambda_span.end() <= outer_span.end()
            );
            let forward_span = ast.expressions().get(site.expression()).unwrap().span();
            assert_eq!(forward_span.source_id(), outer_span.source_id());
            let (((lowered, routes), generated), visited) =
                crate::ssa::refine::route_gate_trace::observe_partial(
                    &[unit.declaration_span(main), forward_span, outer_span],
                    || {
                        let result =
                            generated_routes::observe(|| observe(|| unit.lower_entry(main)));
                        crate::ssa::refine::route_gate_trace::assert_non_last_planner_sites(&[
                            (forward_span, site),
                            (outer_span, outer_call),
                        ]);
                        result
                    },
                );
            // This observer's visited flag counts entry/callback rows, not the new
            // planner stages. Log it alongside the original result; never let it
            // stand in for the existing exact generated or route assertions.
            println!(
                "TM06a actual lowering {expected:?} project={project}: entry-or-callback-visited={visited} result={:?}",
                lowered.as_ref().map(|(_, id)| *id)
            );
            ((lowered, routes), generated)
        };
        let (mut program, entry) = lowered.expect("actual normal Unit private forwarding");
        crate::ssa::verify::verify_program(&program).expect("ordinary immutable verifier");
        crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual LLVM verifies");
        let locate = |decl, kind| {
            let [event] = generated
                .iter()
                .filter(|row| {
                    row.kind == kind
                        && row.source_evidence.owner == UnitCallableTarget::Declaration(decl)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact generated source receipt {decl:?}/{kind:?}: {generated:?}");
            };
            assert_eq!(event.source_unit, source);
            assert_eq!(
                event.source_evidence.owner_span,
                unit.declaration_span(decl)
            );
            event.id
        };
        let worker_id = locate(outer, generated_routes::Kind::DirectBorrowedWorker);
        let hop_id = locate(helper, generated_routes::Kind::DirectBorrowedWorker);
        let thunk_id = locate(main, generated_routes::Kind::DirectBorrowedThunk);
        let module = program.module(entry.module()).unwrap();
        let physical_main = module.function(entry).unwrap();
        let main_span = unit.declaration_span(main);
        assert_eq!(physical_main.origin, Origin::Source(main_span));
        // The ordinary Unit planner retains all three declared instances
        // even when the actual caller also uses private generated workers.
        // Authenticate both rosters separately: a generated worker lowers
        // its own declaration body but carries the caller lambda as Origin.
        assert_eq!(generated.len(), 3);
        let generated_ids = generated
            .iter()
            .map(|row| row.id)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(generated_ids.len(), 3);
        let ordinary = [helper, outer, main].map(|decl| {
            let span = unit.declaration_span(decl);
            let [actor] = module
                .functions
                .iter()
                .filter(|function| {
                    function.origin == Origin::Source(span)
                        && !generated_ids.contains(&function.id())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact ordinary actor for {decl:?} at {span:?}: {routes:?}");
            };
            actor
        });
        assert_eq!(ordinary[2].id(), entry);
        let expected_routes = ordinary
            .iter()
            .map(|actor| {
                let span = actor.origin.span();
                assert_eq!(span.source_id(), unit.parsed().source_id());
                (actor.name.clone(), span.start(), span.end())
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(expected_routes.len(), 3);
        assert_eq!(
            routes.len(),
            1,
            "no ordinary Compatibility or unknown route: {routes:?}"
        );
        assert_eq!(routes.get("refine"), Some(&expected_routes));
        println!("RCB07 actual ordinary routes={routes:?} generated={generated:?}");
        let mut ids = ordinary
            .iter()
            .map(|actor| actor.id())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), 3);
        for row in &generated {
            let actual = module.function(row.id).unwrap();
            assert!(ids.insert(row.id));
            assert_eq!(actual.origin, row.origin);
            assert_eq!(actual.name, row.name);
            assert_eq!(row.origin.span().source_id(), unit.parsed().source_id());
            assert_eq!(row.lowering_span.source_id(), unit.parsed().source_id());
            assert_eq!(row.origin, Origin::Source(lambda_span));
            if row.id == thunk_id {
                assert_eq!(row.source_evidence.lambda, Some((formation, lambda_span)));
                assert_eq!(row.lowering_span, lambda_span);
            } else {
                assert!(row.source_evidence.lambda.is_none());
                let decl = if row.id == worker_id {
                    outer
                } else {
                    assert_eq!(row.id, hop_id);
                    helper
                };
                assert_eq!(row.source_evidence.owner_span, unit.declaration_span(decl));
                assert_eq!(row.lowering_span, unit.declaration_span(decl));
            }
        }
        assert_eq!(ids.len(), 6);
        assert_eq!(
            ids,
            program
                .modules
                .iter()
                .flat_map(|m| m.functions.iter().map(|f| f.id()))
                .collect::<std::collections::BTreeSet<_>>()
        );
        let worker = module.function(worker_id).unwrap();
        let (call_index, wrong) =
            forward_witness(worker, hop_id).expect("same source suffix, capture and retirement");
        assert_eq!(
            unit.sources()
                .slice(worker.instructions[call_index].origin.span()),
            Ok(relay_spelling.as_str())
        );
        let [site]=physical_main.instructions.iter().filter(|row|
            matches!(&row.operation,Operation::DirectCall{callee,..} if *callee==worker_id)
        ).collect::<Vec<_>>()[..] else{panic!("one actual outer worker call");};
        let Operation::DirectCall { arguments, .. } = &site.operation else {
            unreachable!();
        };
        let [list @ EntityId::Loan(_), EntityId::Loan(capture)] = arguments.as_slice() else {
            panic!("ordinary list followed by exact hidden capture");
        };
        assert!(matches!(
            physical_main.entity(EntityId::Loan(*capture)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                ..
            }
        ));
        let list_index = literal_list(physical_main, *list, &unit)
            .expect("actual authored List literal producer and ordered elements");
        let source_binding =
            root_loan(physical_main, EntityId::Loan(*capture), LoanKind::Exclusive)
                .expect("actual exclusive local RootPlace");
        // The existing writable-capture path deliberately separates copyable
        // binding storage immediately before vending the exclusive root loan.
        let Operation::Copy { source: prior } = source_binding.operation else {
            panic!("copyable local capture storage");
        };
        assert_eq!(source_binding.origin, Origin::Source(lambda_span));
        let initializer = produced(physical_main, EntityId::Value(prior))
            .expect("actual local initializer before writable binding copy");
        assert_eq!(
            initializer.operation,
            Operation::Constant(ScalarConstant::Integer(0))
        );
        let initial_span = initializer.origin.span();
        assert_eq!(
            initial_span.start(),
            raw.find("var calls = 0").unwrap() + 12
        );
        assert_eq!(unit.sources().slice(initial_span), Ok("0"));
        let capture_begin = produced(physical_main, EntityId::Loan(*capture)).unwrap();
        assert_eq!(capture_begin.origin, Origin::Source(lambda_span));
        assert!(
            list_index < capture_begin.id.index() && capture_begin.id.index() < site.id.index()
        );
        let [capture_end] = physical_main
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::BorrowEnd { loan: *capture })
            .collect::<Vec<_>>()[..]
        else {
            panic!("capture ends exactly once");
        };
        assert_eq!(capture_end.block, site.block);
        assert!(capture_end.id.index() > site.id.index());
        let helper = module.function(hop_id).unwrap();
        let helper_entry = helper.block(helper.entry_block().unwrap()).unwrap();
        let [EntityId::Loan(root), EntityId::Loan(helper_list)] =
            helper_entry.parameters.as_slice()
        else {
            panic!("capture slot zero, ordinary list slot one");
        };
        let [invoke]=helper.instructions.iter().filter(|row|
            matches!(&row.operation,Operation::DirectCall{callee,..} if *callee==thunk_id)
        ).collect::<Vec<_>>()[..] else{panic!("one authored thunk invocation in the helper loop");};
        let Operation::DirectCall { arguments, .. } = &invoke.operation else {
            unreachable!();
        };
        let [actual @ EntityId::Loan(_), item @ EntityId::Loan(_)] = arguments.as_slice() else {
            panic!("capture and item loans");
        };
        assert!(crate::ssa::refine_subset_tests::from_same_producer(
            helper,
            *actual,
            EntityId::Loan(*root)
        ));
        let argument = produced(helper, *item).expect("actual argument reborrow");
        let Operation::SharedReborrow { source: element } = argument.operation else {
            panic!("actual item reborrow");
        };
        assert_eq!(unit.sources().slice(argument.origin.span()), Ok("x"));
        let element = produced(helper, EntityId::Loan(element)).expect("actual loop element");
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = element.operation
        else {
            panic!("shared loop element");
        };
        let project = produced(helper, EntityId::Place(place)).unwrap();
        let Operation::ContainerElementPlace {
            owner: provider, ..
        } = project.operation
        else {
            panic!("actual List projection");
        };
        let [loop_source]=helper.instructions.iter().filter(|row|
            matches!(row.operation,Operation::SharedReborrow{source: parent}
                if crate::ssa::refine_subset_tests::from_same_producer(helper,EntityId::Loan(parent),EntityId::Loan(*helper_list))))
            .collect::<Vec<_>>()[..] else {panic!("unique loop List provider");};
        let [provider_root] = loop_source.results.as_slice() else {
            panic!("List provider loan");
        };
        assert!(crate::ssa::refine_subset_tests::from_same_producer(
            helper,
            provider,
            *provider_root
        ));
        assert!(
            unit.sources()
                .slice(project.origin.span())
                .unwrap()
                .starts_with(&loop_spelling)
        );
        assert_eq!(argument.block, invoke.block);
        assert!(argument.id.index() < invoke.id.index());
        assert_eq!(
            unit.sources().slice(invoke.origin.span()),
            Ok(invoke_spelling.as_str())
        );
        assert!(helper.instructions.iter().all(|row| !matches!(row.operation,Operation::BorrowEnd{loan}
            if crate::ssa::refine_subset_tests::from_same_producer(helper,EntityId::Loan(loan),EntityId::Loan(*root)))));
        let numeric_mismatch = if expected != BuiltinType::Int {
            let [numeric_result] = worker.return_types.as_slice() else {
                panic!("one actual numeric worker result");
            };
            assert_eq!(
                module.type_kind(*numeric_result),
                Some(&result_kind(expected))
            );
            let thunk = module.function(thunk_id).unwrap();
            for actor in [ordinary[0], ordinary[1], helper, thunk] {
                assert_eq!(actor.return_types, [*numeric_result]);
            }
            let [EntityId::Loan(worker_list), EntityId::Loan(worker_capture)] = worker
                .block(worker.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("original private suffix/capture slots");
            };
            let list_ty = worker
                .entity(EntityId::Loan(*worker_list))
                .unwrap()
                .ty
                .semantic_type();
            let int_ty = worker
                .entity(EntityId::Loan(*worker_capture))
                .unwrap()
                .ty
                .semantic_type();
            assert_eq!(
                module.type_kind(int_ty),
                Some(&result_kind(BuiltinType::Int))
            );
            assert_eq!(
                module.type_kind(list_ty),
                Some(&SsaTypeKind::SequentialContainer {
                    kind: crate::ssa::model::SequentialContainerKind::List,
                    element: int_ty,
                })
            );
            let [
                EntityId::Loan(thunk_capture),
                EntityId::Loan(thunk_parameter),
            ] = thunk
                .block(thunk.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("original private capture/input slots");
            };
            assert_eq!(
                thunk.entity(EntityId::Loan(*thunk_capture)).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: int_ty
                }
            );
            assert_eq!(
                thunk.entity(EntityId::Loan(*thunk_parameter)).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: int_ty
                }
            );
            for (actor, call) in [
                (worker, &worker.instructions[call_index]),
                (physical_main, site),
                (helper, invoke),
            ] {
                let [value @ EntityId::Value(_)] = call.results.as_slice() else {
                    panic!("actual numeric callback return");
                };
                let ty = actor.entity(*value).unwrap().ty.semantic_type();
                assert_eq!(module.type_kind(ty), Some(&result_kind(expected)));
            }
            // The same temporary List owner must be cleaned after its
            // actual short borrowed call. No type-only cleanup search.
            let [EntityId::Value(list_owner)] =
                physical_main.instructions[list_index].results.as_slice()
            else {
                panic!("actual literal List owner");
            };
            let EntityId::Loan(list_loan) = *list else {
                unreachable!();
            };
            let [end] = physical_main
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::BorrowEnd { loan: list_loan })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual List loan end");
            };
            let [drop] = physical_main
                .instructions
                .iter()
                .filter(|row| {
                    matches!(row.operation, Operation::Drop { owner }
                    if crate::ssa::refine_subset_tests::from_same_producer(
                        physical_main, EntityId::Value(owner), EntityId::Value(*list_owner)))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual List owner drop");
            };
            assert_eq!((end.block, drop.block), (site.block, site.block));
            assert!(site.id.index() < end.id.index() && end.id.index() < drop.id.index());
            let [EntityId::Value(result)] = worker.instructions[call_index].results.as_slice()
            else {
                panic!("actual numeric relay result");
            };
            Some((
                worker.instructions[call_index].id,
                *result,
                *numeric_result,
                int_ty,
            ))
        } else {
            None
        };
        let list = *list;
        // Mutate only the actual operand row in the original program, verify
        // the ordinary ABI, then restore it before the independent mutation.
        let (first, second) = {
            let changed = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            let Operation::ContainerConstruct { elements, .. } =
                &mut changed.instructions[list_index].operation
            else {
                unreachable!();
            };
            let [first, second] = elements.as_slice() else {
                unreachable!();
            };
            let original = (*first, *second);
            elements.swap(0, 1);
            assert!(literal_list(changed, list, &unit).is_none());
            original
        };
        crate::ssa::verify::verify_program(&program)
            .expect("same-type List elements remain ordinary valid");
        {
            let changed = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            let Operation::ContainerConstruct { elements, .. } =
                &mut changed.instructions[list_index].operation
            else {
                unreachable!();
            };
            assert_eq!(elements.as_slice(), &[second, first]);
            elements.swap(0, 1);
            assert_eq!(elements.as_slice(), &[first, second]);
            assert_eq!(literal_list(changed, list, &unit), Some(list_index));
        }
        crate::ssa::verify::verify_program(&program).expect("original List operands restored");

        // Same-type substitution is valid ordinary Shared ABI but must not
        // satisfy this actual suffix's short-child identity proof.
        let original = {
            let changed = program
                .module_mut(worker_id.module())
                .unwrap()
                .function_mut(worker_id)
                .unwrap();
            let Operation::DirectCall { arguments, .. } =
                &mut changed.instructions[call_index].operation
            else {
                unreachable!();
            };
            let original = std::mem::replace(&mut arguments[1], wrong);
            assert!(forward_witness(changed, hop_id).is_none());
            original
        };
        crate::ssa::verify::verify_program(&program)
            .expect("same-typed Shared mutation still ordinary-valid");
        {
            let changed = program
                .module_mut(worker_id.module())
                .unwrap()
                .function_mut(worker_id)
                .unwrap();
            let Operation::DirectCall { arguments, .. } =
                &mut changed.instructions[call_index].operation
            else {
                unreachable!();
            };
            assert_eq!(std::mem::replace(&mut arguments[1], original), wrong);
            assert_eq!(forward_witness(changed, hop_id), Some((call_index, wrong)));
        }
        crate::ssa::verify::verify_program(&program).expect("original suffix restored");
        if let Some((call, result, result_ty, wrong_ty)) = numeric_mismatch {
            // Wrong physical width at the actual relay result must be rejected
            // by the ordinary DirectCall verifier; no special ABI is added.
            assert_ne!(result_ty, wrong_ty);
            {
                let changed = program
                    .module_mut(worker_id.module())
                    .unwrap()
                    .function_mut(worker_id)
                    .unwrap();
                assert_eq!(
                    changed.values[result.index()].ty,
                    EntityType::Value(result_ty)
                );
                changed.values[result.index()].ty = EntityType::Value(wrong_ty);
            }
            let errors = crate::ssa::verify::verify_program(&program)
                .expect_err("different physical callback result must fail");
            assert!(
                errors.errors.iter().any(|error| {
                    error.location == crate::ssa::verify::VerifyLocation::Instruction(call)
                        && matches!(
                            error.kind,
                            crate::ssa::verify::VerifyErrorKind::OperationContract { .. }
                        )
                }),
                "exact relay return ABI mismatch: {errors:?}"
            );
            {
                let changed = program
                    .module_mut(worker_id.module())
                    .unwrap()
                    .function_mut(worker_id)
                    .unwrap();
                changed.values[result.index()].ty = EntityType::Value(result_ty);
            }
            crate::ssa::verify::verify_program(&program).expect("original numeric result restored");
        }
    }
}

#[test]
#[ignore = "TM06a legal mixed numeric callback result remains ordinary fallback"]
fn tm06a_mixed_results_do_not_publish_private_worker() {
    // The callback returns Int, while the helper and outer return Long.
    // Explicit conversion remains legal and must never grant the new
    // same-result private receipt, even though every type is Copyable.
    let raw = adapted("Long", "0L", "toLong")
        .replace("step: (Int) -> Long", "step: (Int) -> Int")
        .replace("t + step(x)", "t + step(x).toLong()")
        .replace("; x.toLong() };", "; x };");
    for project in [false, true] {
        let unit = if project {
            UnitSource::analyze_rooted("non-last-mismatch.ko", &raw)
        } else {
            UnitSource::analyze("non-last-mismatch.ko", &raw)
        }
        .expect("legal explicit conversion");
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let helper = unit.declaration("helper", SymbolKind::Function);
        let outer = unit.declaration("outer", SymbolKind::Function);
        let ((lowered, _), generated) =
            generated_routes::observe(|| observe(|| unit.lower_entry(main)));
        let (program, entry) = lowered.expect("ordinary fallback for legal mixed return");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert!(
            generated.iter().all(
                |row| row.kind != generated_routes::Kind::DirectBorrowedWorker
                    || ![helper, outer]
                        .iter()
                        .any(|&decl| row.source_evidence.owner
                            == UnitCallableTarget::Declaration(decl))
            ),
            "mixed result gained a private worker: {generated:?}"
        );
    }
}
