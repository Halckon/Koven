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

#[test]
#[ignore = "finite D10 ordinary dormant-prefix diagnostic; original forced test remains"]
fn original_dormant_prefix_observes_ordinary_route_and_native_output() {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        process::Command,
    };
    let source = original_source();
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
