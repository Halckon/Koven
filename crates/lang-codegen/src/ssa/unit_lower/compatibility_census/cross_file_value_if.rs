//! Ordinary Unit value-if oracle shared by the original source test and
//! its independent byte-extraction/route census test.
use super::{Counts, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::{OrdinaryGraph as Graph, one_query as one},
    model::{
        Definition, EntityId, Function, FunctionId, Operation, Origin, Program, ScalarConstant,
        TerminatorKind,
    },
    render::render_program,
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, declaration, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SourceUnitInput},
    source::{SourceId, SourceMap, Span},
    type_checking::standard_environments,
};

fn original_sources() -> (String, String) {
    let old = include_str!("../../unit_lower_tests.rs")
        .split_once("fn copyable_value_if_merges_results_deterministically_across_files() {")
        .unwrap()
        .1;
    let literal = |path: &str| {
        let marker = format!("\"{path}\",\n        \"");
        let authored = old
            .split_once(&marker)
            .unwrap()
            .1
            .split_once("\",\n    );")
            .unwrap()
            .0;
        // The Rust fixture uses escaped newlines and line continuations,
        // not a change to the authored Koven source.
        let mut lines = authored.split("\\\n");
        let mut text = lines.next().unwrap().to_owned();
        for line in lines {
            text.push_str(line.trim_start());
        }
        text.replace("\\n", "\n")
    };
    (literal("p/provider.ko"), literal("q/consumer.ko"))
}

fn constant<'f>(
    graph: &Graph<'f>,
    block: crate::ssa::model::BlockId,
    expected: ScalarConstant,
    origin: Span,
) -> EntityId {
    let row = one(
        graph.ops(block).unwrap().into_iter().filter(|row| {
            row.operation == Operation::Constant(expected.clone())
                && row.origin == Origin::Source(origin)
        }),
        "one actual source-qualified constant on the selected path",
    )
    .unwrap();
    let [value @ EntityId::Value(_)] = row.results.as_slice() else {
        panic!("scalar constant")
    };
    *value
}
fn literal_span(sources: &SourceMap, function: Span, prefix: &str, value: &str) -> Span {
    let text = sources.slice(function).unwrap();
    assert_eq!(text.matches(prefix).count(), 1);
    let start = function.start() + text.find(prefix).unwrap() + prefix.len();
    let span = sources
        .span(function.source_id(), start, start + value.len())
        .unwrap();
    assert_eq!(sources.slice(span), Ok(value));
    span
}

fn direct(
    graph: &Graph<'_>,
    target: FunctionId,
) -> (crate::ssa::model::InstructionId, Vec<EntityId>) {
    let call = one(
        graph
            .instructions
            .iter()
            .copied()
            .filter(|row| matches!(row.operation, Operation::DirectCall { .. })),
        "one real direct call",
    )
    .unwrap();
    let Operation::DirectCall {
        callee,
        receiver,
        arguments,
    } = &call.operation
    else {
        unreachable!()
    };
    assert_eq!(*callee, target);
    assert!(receiver.is_none());
    (call.id, arguments.clone())
}
fn returned(function: &Function) -> EntityId {
    let values = one(
        function
            .blocks
            .iter()
            .filter_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Return { values } => Some(values),
                _ => None,
            }),
        "one actual return",
    )
    .unwrap();
    let [value] = values.as_slice() else {
        panic!("scalar return")
    };
    EntityId::Value(*value)
}
fn verify(
    program: &Program,
    id: FunctionId,
    sources: &SourceMap,
    [entry_span, select_span, use_span]: [Span; 3],
    routes: &Counts,
    layout: &str,
) -> bool {
    verify_program(program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program(program).expect("actual LLVM");
    let module = program.module(id.module()).unwrap();
    let entry = module.function(id).unwrap();
    assert_eq!(entry.origin, Origin::Source(entry_span));
    let emitted = |span| {
        one(
            module
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(span)),
            "one exact source-qualified function",
        )
        .unwrap()
    };
    let select = emitted(select_span);
    let use_ = emitted(use_span);
    let mut all_refine = true;
    for function in [entry, select, use_] {
        let span = function.origin.span();
        let key = (function.name.clone(), span.start(), span.end());
        let found = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        let [route] = found.as_slice() else {
            panic!("one actual route {layout} {key:?}: {found:?}")
        };
        println!("value-if {layout} {route}: {:?}/{span:?}", function.id);
        all_refine &= *route == "refine";
    }

    // q invokes the real p declaration with the two original source values.
    let graph = Graph::new(entry).unwrap();
    let root = entry.entry_block().unwrap();
    let (call, args) = direct(&graph, select.id);
    let call = entry.instruction(call).unwrap();
    assert_eq!(sources.slice(call.origin.span()), Ok("p.select(false, 9)"));
    let [flag, carried] = args.as_slice() else {
        panic!("two actual q arguments")
    };
    let false_seed = constant(
        &graph,
        root,
        ScalarConstant::Boolean(false),
        literal_span(sources, entry_span, "p.select(", "false"),
    );
    let nine = constant(
        &graph,
        root,
        ScalarConstant::Integer(9),
        literal_span(sources, entry_span, "false, ", "9"),
    );
    graph.anchored(*flag, &[false_seed]).unwrap();
    graph.anchored(*carried, &[nine]).unwrap();
    let [selected @ EntityId::Value(_)] = call.results.as_slice() else {
        panic!("actual q call result")
    };
    graph.anchored(returned(entry), &[*selected]).unwrap();

    // p.select's real Boolean controls the two source-selected integers; the
    // second call operand must retain the actual carried parameter.
    let graph = Graph::new(select).unwrap();
    let root = select.entry_block().unwrap();
    let [flag @ EntityId::Value(_), carried @ EntityId::Value(_)] =
        graph.block(root).unwrap().parameters.as_slice()
    else {
        panic!("p.select actual formals")
    };
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &graph.term(root).unwrap().kind
    else {
        panic!("actual if branches")
    };
    graph
        .anchored(EntityId::Value(*condition), &[*flag])
        .unwrap();
    assert_ne!(when_true.target, when_false.target);
    graph.incoming_from(when_true.target, &[root]).unwrap();
    graph.incoming_from(when_false.target, &[root]).unwrap();
    let one_seed = constant(
        &graph,
        when_true.target,
        ScalarConstant::Integer(1),
        literal_span(sources, select_span, "if (flag) ", "1"),
    );
    let two_seed = constant(
        &graph,
        when_false.target,
        ScalarConstant::Integer(2),
        literal_span(sources, select_span, "else ", "2"),
    );
    let then = graph.branch(when_true.target).unwrap();
    let otherwise = graph.branch(when_false.target).unwrap();
    assert_eq!(then.target, otherwise.target);
    let join = then.target;
    graph
        .incoming_from(join, &[when_true.target, when_false.target])
        .unwrap();
    let (call, args) = direct(&graph, use_.id);
    let call = select.instruction(call).unwrap();
    assert_eq!(call.block, join);
    assert_eq!(
        sources.slice(call.origin.span()),
        Ok("use(if (flag) 1 else 2, carried)")
    );
    let [result, carried_argument] = args.as_slice() else {
        panic!("two actual use arguments")
    };
    assert_ne!(result, carried_argument);
    assert!(
        matches!(select.entity(*result).unwrap().definition, Definition::BlockParameter { block, .. } if block == join)
    );
    let true_result = graph.argument(then, *result).unwrap();
    let false_result = graph.argument(otherwise, *result).unwrap();
    graph.anchored(true_result, &[one_seed]).unwrap();
    graph.anchored(false_result, &[two_seed]).unwrap();
    graph.anchored(*carried_argument, &[*carried]).unwrap();
    assert!(graph.anchored(true_result, &[two_seed]).is_err());
    assert!(graph.anchored(false_result, &[one_seed]).is_err());
    let [value @ EntityId::Value(_)] = call.results.as_slice() else {
        panic!("actual use result")
    };
    graph.anchored(returned(select), &[*value]).unwrap();

    // The called body must return the selected formal, not the carried one.
    let graph = Graph::new(use_).unwrap();
    let [selected, carried] = graph
        .block(use_.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("two use formals")
    };
    graph.anchored(returned(use_), &[*selected]).unwrap();
    assert!(graph.anchored(returned(use_), &[*carried]).is_err());
    all_refine
}

#[test]
fn original_cross_file_value_if_keeps_actual_source_selection_and_determinism() {
    let (provider_text, consumer_text) = original_sources();
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(&mut sources, "p/provider.ko", &provider_text);
    let (consumer_source, consumer) = parsed(&mut sources, "q/consumer.ko", &consumer_text);
    assert_original_cross_file_value_if(
        &sources,
        (provider_source, &provider),
        (consumer_source, &consumer),
    );
}

pub(in crate::ssa) fn assert_original_cross_file_value_if(
    sources: &SourceMap,
    (provider_source, provider): (SourceId, &lang_frontend::parser::ParsedFile),
    (consumer_source, consumer): (SourceId, &lang_frontend::parser::ParsedFile),
) {
    let (provider_text, consumer_text) = original_sources();
    assert_eq!(
        sources.source_text(provider_source),
        Ok(provider_text.as_str())
    );
    assert_eq!(
        sources.source_text(consumer_source),
        Ok(consumer_text.as_str())
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (names_env, environment) = standard_environments();
    let (names, typed, owned) = analyze(sources, &inputs, &names_env, &environment);
    let entry = declaration(&names, "q", "entry");
    let select = declaration(&names, "p", "select");
    let use_ = declaration(&names, "p", "use");
    let span = |id: DeclarationId, src, file: &lang_frontend::parser::ParsedFile| {
        let row = &names.names().index().declarations()[id.index()];
        assert_eq!(row.id(), id);
        assert_eq!(row.name_span().source_id(), src);
        file.ast().items().get(row.root()).unwrap().span()
    };
    let spans = [
        span(entry, consumer_source, consumer),
        span(select, provider_source, provider),
        span(use_, provider_source, provider),
    ];
    let mut rendered = Vec::new();
    let mut all_refine = true;
    for (layout, actual) in [
        ("original source registration", &inputs),
        ("reversed source registration", &reversed),
    ] {
        let (lowered, routes) = observe(|| {
            lower_scalar_unit_with_entry(
                sources,
                actual,
                &names,
                &environment,
                &typed,
                &owned,
                entry,
            )
        });
        let (program, id) = lowered.expect("ordinary original source lowers");
        all_refine &= verify(&program, id, sources, spans, &routes, layout);
        rendered.push(render_program(&program));
    }
    assert_eq!(
        rendered[0], rendered[1],
        "ordinary source permutation deterministic"
    );
    assert!(
        all_refine,
        "all actual authored functions must complete on Refine"
    );
}
