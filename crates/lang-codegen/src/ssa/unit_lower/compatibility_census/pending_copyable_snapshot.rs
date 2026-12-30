//! Ordinary snapshot evidence shared by the original Rooted test and a
//! distinct q-only MemoryDocument control (one lowering per selector).
use super::{Counts, SymbolKind, UnitSource, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::{OrdinaryGraph as Graph, one_query as one},
    model::{EntityId, FunctionId, Operation, Origin, Program, ScalarConstant, TerminatorKind},
    unit_lower::constant::lower_constant_unit_with_entry,
    unit_lower_test_support::{declaration, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{
        DeclarationId, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::check_compilation_unit_constant_ownership,
    source::{SourceMap, Span},
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn original_sources() -> (String, String) {
    let old = include_str!("../../unit_constant_tests.rs");
    let decode = |literal: &str| literal.replace("\\n", "\n").replace("\\\"", "\"");
    let body = old
        .split_once("fn pending_copyable_argument_keeps_its_pre_loop_snapshot() {")
        .unwrap()
        .1
        .split_once("let source = \"")
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0;
    let provider = old
        .split_once("fn try_lower_constant_fixture(")
        .unwrap()
        .1
        .split_once("\"p/provider.ko\",\n        \"")
        .unwrap()
        .1
        .split_once("\",\n    );")
        .unwrap()
        .0;
    assert!(old.contains("&format!(\"package q\\n{consumer}\")"));
    (decode(provider), format!("package q\n{}", decode(body)))
}

fn verify_snapshot(
    program: &Program,
    id: FunctionId,
    sources: &SourceMap,
    worker: Span,
    sink: Span,
    routes: &Counts,
    layout: &str,
) -> (bool, String) {
    verify_program(program).expect("actual ordinary SSA");
    let llvm = crate::llvm::render_verified_program(program).expect("actual LLVM");
    let module = program.module(id.module()).unwrap();
    let entry = module.function(id).unwrap();
    assert_eq!(entry.origin, Origin::Source(worker));
    let callee = one(
        module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(sink)),
        "one actual source consume instance",
    )
    .unwrap();
    let key = (entry.name.clone(), worker.start(), worker.end());
    let actual_routes = routes
        .iter()
        .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    let [route] = actual_routes.as_slice() else {
        panic!("{layout}: one actual emitted worker route {actual_routes:?}");
    };
    println!("copyable-snapshot ordinary {layout} actual {route}: {id:?}/{worker:?}");

    // Keep the original physical ownership oracle, but permit legitimate
    // dominating scalar values rather than requiring gratuitous phi columns.
    let graph = Graph::new(entry).unwrap();
    let root = entry.entry_block().unwrap();
    let [flag @ EntityId::Value(_)] = graph.block(root).unwrap().parameters.as_slice() else {
        panic!("actual own Boolean selector");
    };
    let initial = one(
        graph
            .ops(root)
            .unwrap()
            .into_iter()
            .filter(|i| i.operation == Operation::Constant(ScalarConstant::Boolean(true))),
        "initial once = true",
    )
    .unwrap();
    let text = sources.slice(worker).unwrap();
    let literal = |prefix: &str, value: &str| {
        assert_eq!(text.matches(prefix).count(), 1);
        let start = worker.start() + text.find(prefix).unwrap() + prefix.len();
        let span = sources
            .span(worker.source_id(), start, start + value.len())
            .unwrap();
        assert_eq!(sources.slice(span), Ok(value));
        Origin::Source(span)
    };
    assert_eq!(initial.origin, literal("var once = ", "true"));
    let [seed @ EntityId::Value(_)] = initial.results.as_slice() else {
        panic!("actual scalar initial value");
    };
    let call = one(
        graph
            .instructions
            .iter()
            .copied()
            .filter(|i| matches!(i.operation, Operation::DirectCall { .. })),
        "actual consume call",
    )
    .unwrap();
    let Operation::DirectCall {
        callee: target,
        receiver,
        arguments,
    } = &call.operation
    else {
        unreachable!()
    };
    assert_eq!(*target, callee.id);
    assert!(receiver.is_none() && arguments.len() == 2);
    assert_eq!(call.origin.span().source_id(), worker.source_id());
    let expected_call = text
        .split_once("val result = ")
        .unwrap()
        .1
        .strip_suffix(" }")
        .unwrap();
    assert_eq!(sources.slice(call.origin.span()), Ok(expected_call));

    let conditional = |block| match &graph.term(block).unwrap().kind {
        TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } => (EntityId::Value(*condition), when_true, when_false),
        term => panic!("original actual conditional: {term:?}"),
    };
    let (outer_condition, then, otherwise) = conditional(root);
    graph.anchored(outer_condition, &[*flag]).unwrap();
    let enter = graph.branch(then.target).unwrap();
    let (named, body, exit) = conditional(enter.target);
    graph
        .incoming_from(enter.target, &[then.target, body.target])
        .unwrap();
    let initial_named = graph.argument(enter, named).unwrap();
    graph.anchored(initial_named, &[*seed]).unwrap();
    let back = graph.branch(body.target).unwrap();
    assert_eq!(back.target, enter.target);
    let updated_named = graph.argument(back, named).unwrap();
    let updated = graph.definition(updated_named).unwrap();
    assert_eq!(updated.block, body.target);
    assert_eq!(
        updated.operation,
        Operation::Constant(ScalarConstant::Boolean(false))
    );
    assert_eq!(updated.origin, literal("{ once = ", "false"));
    graph
        .incoming_from(call.block, &[exit.target, otherwise.target])
        .unwrap();
    let exit_edge = graph.branch(exit.target).unwrap();
    assert_eq!(exit_edge.target, call.block);

    // A real live column changes on each loop edge. A Call argument must
    // instead trace on every predecessor (including cycles) to the single
    // source-qualified pre-loop true producer. Verifier proves dominance if
    // that initial producer remains directly available at the call.
    assert_ne!(arguments[0], named);
    graph.anchored(arguments[0], &[*seed]).unwrap();
    assert!(graph.anchored(named, &[*seed]).is_err());
    assert!(graph.anchored(updated_named, &[*seed]).is_err());
    println!(
        "copyable-snapshot {layout} seed={seed:?} live={named:?} updated={updated_named:?} actual_arg0={:?} actual_call={:?}",
        arguments[0], call.id
    );
    (*route == "refine", llvm)
}

pub(in crate::ssa) fn assert_original_pending_copyable_rooted(raw: &str) -> (Program, String) {
    let (provider, consumer) = original_sources();
    assert_eq!(consumer, format!("package q\n{raw}"));
    // Exact original two-file Rooted constant-capability fixture, now
    // lowered once on the ordinary route by its original test selector.
    let mut sources = SourceMap::new();
    let (provider_source, provider_file) = parsed(&mut sources, "p/provider.ko", &provider);
    let (consumer_source, consumer_file) = parsed(&mut sources, "q/consumer.ko", &consumer);
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider_file),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer_file),
    ];
    let (names_env, environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
        .unwrap()
        .validate_constants()
        .unwrap();
    let owned =
        check_compilation_unit_constant_ownership(&sources, &inputs, &names, &environment, &typed)
            .unwrap()
            .validate()
            .unwrap();
    let entry = declaration(&names, "q", "entry");
    let sink = declaration(&names, "q", "consume");
    let span = |id: DeclarationId| {
        let row = &names.names().index().declarations()[id.index()];
        assert_eq!(row.name_span().source_id(), consumer_source);
        consumer_file.ast().items().get(row.root()).unwrap().span()
    };
    let (lowered, routes) = observe(|| {
        lower_constant_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &environment,
            &typed,
            &owned,
            entry,
        )
    });
    let (program, id) = lowered.expect("original two-file default constant Unit lowers");
    let (rooted, llvm) = verify_snapshot(
        &program,
        id,
        &sources,
        span(entry),
        span(sink),
        &routes,
        "original two-file Rooted constant Unit",
    );

    assert!(rooted, "original Rooted entry must complete through Refine");
    (program, llvm)
}

#[test]
fn original_pending_copyable_prefix_keeps_its_pre_loop_snapshot_on_default_routes() {
    let (_, consumer) = original_sources();
    // MemoryDocument intentionally contains only q's exact source; the
    // original p provider is not referenced by any declaration in q. This
    // independently exercises ordinary Unit, not the original two-file set.
    let unit = UnitSource::analyze("q/consumer.ko", &consumer)
        .expect("source-only MemoryDocument is legal");
    unit.assert_frontend_clean();
    let entry = unit.declaration("entry", SymbolKind::Function);
    let sink = unit.declaration("consume", SymbolKind::Function);
    let (lowered, routes) = observe(|| unit.lower_entry(entry));
    let (program, id) = lowered.expect("source-only MemoryDocument Unit lowers");
    let (memory, _) = verify_snapshot(
        &program,
        id,
        unit.sources(),
        unit.declaration_span(entry),
        unit.declaration_span(sink),
        &routes,
        "q-only MemoryDocument Unit",
    );

    assert!(
        memory,
        "q-only MemoryDocument entry must complete through Refine"
    );
}
