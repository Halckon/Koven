//! Exact existing dormant-prefix source, ordinary route and the same emitted object.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::OrdinaryGraph as Graph,
    model::{EntityId, Operation, Origin, ScalarConstant, TerminatorKind},
    verify::verify_program,
};

fn original_source() -> &'static str {
    include_str!("../../../native_return_control_tests.rs")
        .split_once("fn an_exiting_call_prefix_does_not_emit_a_dormant_callback_callee() {")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

// Shared by the original native test, replacing only its forced native lower.
// All already-observed physical and native assertions remain on one ordinary product.
pub(crate) fn assert_original_dormant_prefix_native(source: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        process::Command,
    };
    assert_eq!(source, original_source(), "original native fixture bytes");
    let unit = UnitSource::analyze("dormant-callback-callee.ko", source)
        .expect("FAIL: exact original MemoryDocument frontend");
    unit.assert_frontend_clean();
    assert_eq!(
        unit.sources().source_text(unit.parsed().source_id()),
        Ok(source)
    );
    let declaration = |name| unit.declaration(name, SymbolKind::Function);
    let span = |name| unit.declaration_span(declaration(name));
    let (lowered, routes) = observe(|| unit.lower_entry(declaration("main")));
    let (program, entry) = lowered.expect("FAIL: original ordinary lowering");
    verify_program(&program).expect("FAIL: ordinary SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("FAIL: ordinary LLVM");
    let module = program.module(entry.module()).unwrap();
    let source_function = |name| {
        let expected = span(name);
        let found = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(expected))
            .collect::<Vec<_>>();
        let [function] = found.as_slice() else {
            panic!("FAIL: {name} source function count {}", found.len())
        };
        *function
    };
    let main = source_function("main");
    let choose = source_function("choose");
    let tick = source_function("tick");
    let mut route_ok = true;
    for function in [main, choose, tick] {
        let origin = function.origin.span();
        let key = (function.name.clone(), origin.start(), origin.end());
        let actual = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        eprintln!(
            "dormant-prefix memory route {:?}/{origin:?}: {actual:?}",
            function.id()
        );
        route_ok &= actual == ["refine"];
    }
    let structural = catch_unwind(AssertUnwindSafe(|| {
        assert_eq!(entry, main.id(), "actual main entry");
        // The same original absent-callee oracle, now applied to the observed product.
        assert!(
            program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .all(|function| function.origin != Origin::Source(span("dormant")))
        );
        let lambdas = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter_map(|(_, node)| {
                matches!(
                    node.payload(),
                    lang_frontend::parser::Expression::Lambda { .. }
                )
                .then_some(node.span())
            })
            .collect::<Vec<_>>();
        let [lambda] = lambdas.as_slice() else {
            panic!("one original dormant lambda")
        };
        assert_eq!(unit.sources().slice(*lambda), Ok(r#"{ println("dead") }"#));
        assert!(
            program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .all(|function| {
                    let origin = function.origin.span();
                    origin.source_id() != lambda.source_id()
                        || origin.start() < lambda.start()
                        || origin.end() > lambda.end()
                }),
            "the unentered lambda has no emitted source callable"
        );
        let calls = choose
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("OBSERVED (nonpass): one prefix call: {calls:?}")
        };
        assert!(
            matches!(call.operation, Operation::DirectCall { callee, .. } if callee == tick.id())
        );
        assert_eq!(unit.sources().slice(call.origin.span()), Ok("tick()"));
        assert!(!choose.instructions.iter().any(|i| matches!(
            i.operation,
            Operation::ClosureConstruct { .. } | Operation::CallableInvoke { .. }
        )));
        let graph = Graph::new(choose).unwrap();
        let returns = choose
            .blocks
            .iter()
            .filter_map(|b| match b.terminator.as_ref().map(|t| &t.kind) {
                Some(TerminatorKind::Return { values }) => Some(values),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [returned] = returns.as_slice() else {
            panic!("OBSERVED (nonpass): one actual return")
        };
        let [returned] = returned.as_slice() else {
            panic!("OBSERVED (nonpass): one actual return value")
        };
        let constants = choose
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::Constant(ScalarConstant::Integer(7))))
            .collect::<Vec<_>>();
        let [value] = constants.as_slice() else {
            panic!("OBSERVED (nonpass): exact authored seven")
        };
        assert_eq!(unit.sources().slice(value.origin.span()), Ok("7"));
        let [seed @ EntityId::Value(_)] = value.results.as_slice() else {
            panic!("OBSERVED (nonpass): one actual scalar seed")
        };
        graph
            .anchored(EntityId::Value(*returned), &[*seed])
            .unwrap();
    }));
    // Link and run exactly the already-observed program, not a second lowering.
    let directory = TestDirectory::create();
    let object = directory.join("program.o");
    let executable = directory.join("program");
    crate::llvm::emit_verified_object(&program, unit.sources(), entry, &object)
        .expect("FAIL: actual observed object emission");
    let mut link = Command::new(crate::test_support::clang());
    link.arg(&object).arg("-o").arg(&executable);
    if cfg!(target_os = "linux") {
        link.arg("-lm");
    }
    let linked = link.output().expect("FAIL: system clang");
    assert!(linked.status.success(), "FAIL: link {linked:?}");
    let run = Command::new(&executable)
        .output()
        .expect("FAIL: actual native executable");
    assert_success(&run, b"prefix\nok\n");
    assert!(
        route_ok && structural.is_ok(),
        "OBSERVED (nonpass): same-object native passed, route_ok={route_ok}, original_structure={}",
        structural.is_ok()
    );
    eprintln!("dormant-prefix memory PASS: exact ordinary routes, source/SSA/LLVM and native");
}

#[test]
#[ignore = "finite D10 original dormant-prefix first admission gate; no native replay"]
fn original_dormant_prefix_observes_first_gate_and_operand_frontier() {
    use crate::ssa::refine::route_gate_trace;
    use lang_frontend::{
        parser::Expression,
        type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
    };
    let source = original_source();
    // Original raw 303B (302B through the final declaration's end); SHA256
    // ec1ecfa00b260750d9941a1e47ecf7caa7d0494a1eaeecdb4040c79151497e41.
    assert_eq!(source.len(), 303);
    let unit = UnitSource::analyze("dormant-callback-callee.ko", source)
        .expect("original exact MemoryDocument frontend");
    unit.assert_frontend_clean();
    assert_eq!(
        unit.sources().source_text(unit.parsed().source_id()),
        Ok(source)
    );
    let declaration = |name| unit.declaration(name, SymbolKind::Function);
    let choose = declaration("choose");
    let span = unit.declaration_span(choose);
    assert_eq!((span.start(), span.end()), (129, 214));
    let source_unit = unit.names().names().index().declarations()[choose.index()].source_unit();
    let ast = unit.parsed().ast();
    let exact = |text: &str| {
        let rows = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                let origin = node.span();
                (origin.source_id() == span.source_id()
                    && origin.start() >= span.start()
                    && origin.end() <= span.end()
                    && unit.sources().slice(origin) == Ok(text))
                .then_some(UnitExpressionId::new(source_unit, id))
            })
            .collect::<Vec<_>>();
        let [id] = rows.as_slice() else {
            panic!("one original operand {text}: {rows:?}")
        };
        *id
    };
    let call = exact(r#"dormant(tick(), return 7, { println("dead") })"#);
    let tick = exact("tick()");
    let exit = exact("return 7");
    let dead = exact(r#"{ println("dead") }"#);
    // Query the exact new helper on the real prepared input, independent of
    // whether another family short-circuits the ordinary route. Same lowering.
    let call_span = ast.expressions().get(call.expression()).unwrap().span();
    let (((lowered, routes), visited), nominations) =
        route_gate_trace::abandoned_prefix::observe((span, call, call_span), || {
            route_gate_trace::observe_partial(&[span], || {
                observe(|| unit.lower_entry(declaration("main")))
            })
        });
    assert!(visited, "missing exact actual choose admission evidence");
    assert_eq!(
        nominations,
        [true],
        "exact new predicate nominates the real abandoned prefix"
    );

    let Expression::Call { arguments, .. } =
        ast.expressions().get(call.expression()).unwrap().payload()
    else {
        panic!("original call expression");
    };
    assert_eq!(
        arguments.iter().map(|arg| arg.value).collect::<Vec<_>>(),
        [tick.expression(), exit.expression(), dead.expression()]
    );
    let typed = unit.types();
    let owned = unit.ownership();
    let descriptor = typed.call(call).expect("actual dormant typed target");
    assert_eq!(
        descriptor.target(),
        UnitCallTarget::Declaration(declaration("dormant"))
    );
    assert!(descriptor.receiver().is_none() && descriptor.borrow_return().is_none());
    assert!(descriptor.instance().type_arguments().is_empty());
    let int = typed.types().builtin(BuiltinType::Int).unwrap();
    let unit_type = typed.types().builtin(BuiltinType::Unit).unwrap();
    assert_eq!(descriptor.return_type(), unit_type);
    let [first, second, third] = descriptor.arguments() else {
        panic!("three actual mappings")
    };
    for (ordinal, mapping) in [first, second, third].into_iter().enumerate() {
        assert_eq!(
            (mapping.argument_index(), mapping.parameter_index()),
            (ordinal, ordinal)
        );
        assert!(mapping.mode() == ParameterMode::Borrow && !mapping.crosses_thread());
    }
    assert_eq!(
        (first.parameter_type(), second.parameter_type()),
        (int, int)
    );
    assert_eq!(
        typed.call(tick).unwrap().target(),
        UnitCallTarget::Declaration(declaration("tick"))
    );
    assert_eq!(typed.expression_type(tick), Some(int));
    assert!(matches!(
        ast.expressions().get(exit.expression()).unwrap().payload(),
        Expression::Return { value: Some(_), .. }
    ));
    assert!(matches!(
        ast.expressions().get(dead.expression()).unwrap().payload(),
        Expression::Lambda { .. }
    ));
    assert!(owned.call_site_was_entered(call));
    assert_eq!(owned.call_may_dispatch(call), Some(false));
    assert_eq!(owned.call_may_dispatch(tick), Some(true));
    assert_eq!(typed.expression_falls_through(call), Some(false));
    assert_eq!(typed.expression_falls_through(tick), Some(true));
    assert_eq!(typed.expression_falls_through(exit), Some(false));
    assert!(owned.call_argument_completed(tick));
    assert!(!owned.call_argument_completed(exit));
    assert!(!owned.call_argument_completed(dead));
    assert!(!owned.lambda_was_entered(dead));
    eprintln!(
        "dormant-prefix exact typed mappings={:?} completed=[true,false,false] call-dispatch=false",
        descriptor.arguments()
    );
    let (program, entry) = lowered.expect("ordinary source lowering");
    verify_program(&program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual ordinary LLVM");
    let module = program.module(entry.module()).unwrap();
    let rows = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(span))
        .collect::<Vec<_>>();
    let [function] = rows.as_slice() else {
        panic!("one actual choose source instance")
    };
    let key = (function.name.clone(), span.start(), span.end());
    let actual = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    eprintln!(
        "dormant-prefix exact first-gate trace result {:?}/{span:?}: {actual:?}",
        function.id()
    );
    // A Compatibility diagnosis is not acceptance; the historical native receipt
    // already exists and is deliberately not repeated by this diagnostic.
    assert_eq!(
        actual,
        ["refine"],
        "OBSERVED (nonpass): actual route trace, no native replay"
    );
}

#[test]
fn original_completed_callback_prefix_rejects_abandoned_prefix_nomination() {
    use crate::native_tests::return_control_tests::completed_callback_prefix_source;
    use crate::ssa::refine::route_gate_trace::abandoned_prefix;
    use lang_frontend::{
        parser::Expression,
        type_checking::{UnitCallTarget, UnitExpressionId},
    };

    // Exactly the plain-source variant of the existing native callable-view
    // prefix test. It already forms a real borrowed callable before returning.
    let source = completed_callback_prefix_source("{ println(marker) }");
    let unit = UnitSource::analyze("completed-callback-prefix.ko", &source)
        .expect("original legal completed callback prefix");
    unit.assert_frontend_clean();
    assert_eq!(
        unit.sources().source_text(unit.parsed().source_id()),
        Ok(source.as_str())
    );
    let choose = unit.declaration("choose", SymbolKind::Function);
    let span = unit.declaration_span(choose);
    let source_unit = unit.names().names().index().declarations()[choose.index()].source_unit();
    let ast = unit.parsed().ast();
    let calls = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            let call_span = node.span();
            (call_span.source_id() == span.source_id()
                && call_span.start() >= span.start()
                && call_span.end() <= span.end()
                && unit.sources().slice(call_span) == Ok("dormant({ println(marker) }, return 7)"))
            .then_some((UnitExpressionId::new(source_unit, id), call_span))
        })
        .collect::<Vec<_>>();
    let [(call, call_span)] = calls.as_slice() else {
        panic!("one exact adjacent call")
    };
    let Expression::Call { arguments, .. } =
        ast.expressions().get(call.expression()).unwrap().payload()
    else {
        panic!("actual call")
    };
    let [formed, exit] = arguments.as_slice() else {
        panic!("two actual operands")
    };
    let lambda = UnitExpressionId::new(source_unit, formed.value);
    let returning = UnitExpressionId::new(source_unit, exit.value);
    assert!(matches!(
        ast.expressions().get(formed.value).unwrap().payload(),
        Expression::Lambda { .. }
    ));
    assert!(matches!(
        ast.expressions().get(exit.value).unwrap().payload(),
        Expression::Return { .. }
    ));
    let owned = unit.ownership();
    let typed = unit.types();
    assert_eq!(
        typed.call(*call).unwrap().target(),
        UnitCallTarget::Declaration(unit.declaration("dormant", SymbolKind::Function))
    );
    assert!(owned.call_site_was_entered(*call));
    assert_eq!(owned.call_may_dispatch(*call), Some(false));
    assert!(owned.call_argument_completed(lambda));
    assert!(owned.lambda_was_entered(lambda));
    assert!(!owned.call_argument_completed(returning));
    assert_eq!(typed.expression_falls_through(returning), Some(false));
    let (lowered, nominations) = abandoned_prefix::observe((span, *call, *call_span), || {
        unit.lower_entry(unit.declaration("main", SymbolKind::Function))
    });
    assert_eq!(
        nominations,
        [false],
        "the exact new predicate must reject the already-formed callable prefix"
    );
    let (program, entry) = lowered.expect("existing ordinary callable prefix still lowers");
    verify_program(&program).expect("existing actual SSA still verifies");
    crate::llvm::render_verified_program_with_entry(&program, entry)
        .expect("existing actual LLVM still verifies");
    // No assertion on overall route: independent families may support it.
}
