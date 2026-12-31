//! Source-authenticated sibling factory physical boundary, no route expansion.
//! The exact complementary source is still deferred. The separate straight-
//! line neighbor retains every acquisition and sibling declaration, changing
//! only the consume branch to two ordinary unconditional owner deliveries.
mod ordinary;
use super::physical::factory::{FactorySource, checked_first};
use crate::ssa::{
    model::{Operation, Origin},
    unit_lower::{compatibility_census::observe, lower_scalar_unit_with_entry},
    unit_lower_test_support::{analyze, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, SymbolKind},
    source::{SourceMap, Span},
    type_checking::{UnitCallTarget, UnitExpressionId, standard_environments},
};

fn original_sources() -> (String, String) {
    let fixture = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    let raw = |text: &str| {
        text.split_once("r#\"")
            .unwrap()
            .1
            .split_once("\"#")
            .unwrap()
            .0
            .to_owned()
    };
    let caller = raw(fixture.split_once("const MAIN_SOURCE: &str =").unwrap().1)
        .replace(
            "fun sink(own item: Guard): Unit { println(\"consume\") }\n",
            "",
        )
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    let sibling = raw(fixture
        .split_once(
            "fn project_complementary_conditional_resource_resolves_distinct_sibling_sinks()",
        )
        .unwrap()
        .1);
    assert_eq!((caller.len(), sibling.len()), (359, 128));
    let caller = caller.replacen("val first = Guard(\"first\")", "val first = makeFirst()", 1);
    let sibling = format!("{sibling}fun makeFirst(): Guard = Guard(\"first\")\n");
    assert_eq!((caller.len(), sibling.len()), (356, 168));
    (caller, sibling)
}

fn sources() -> (String, String) {
    let (caller, sibling) = original_sources();
    assert_eq!(caller.matches(super::INNER).count(), 1);
    (
        caller.replacen(super::INNER, "sinkFirst(first)\n    sinkSecond(second)", 1),
        sibling,
    )
}

#[test]
#[ignore = "CF-X03 private physical acquisition diagnostic; not combined pair acceptance"]
fn factory_pair_neighbor_actual_sibling_heap_return_and_first_slot() {
    let (caller, sibling) = sources();
    let mut map = SourceMap::new();
    let (a, a_file) = parsed(&mut map, "Main.ko", &caller);
    let (b, b_file) = parsed(&mut map, "Sink.ko", &sibling);
    let inputs = [
        SourceUnitInput::new("src", "Main.ko", a, &a_file),
        SourceUnitInput::new("src", "Sink.ko", b, &b_file),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (names_env, environment) = standard_environments();
    let (names, typed, owned) = analyze(&map, &inputs, &names_env, &environment);
    let index = names.names().index();
    let declaration = |name, src, file: &lang_frontend::parser::ParsedFile| {
        let [row] = index
            .declarations()
            .iter()
            .filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name() == name
                    && row.name_span().source_id() == src
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-qualified declaration");
        };
        (
            row.id(),
            row.source_unit(),
            file.ast().items().get(row.root()).unwrap().span(),
        )
    };
    let (main, _, _) = declaration("main", a, &a_file);
    let (_, caller_unit, worker) = declaration("work", a, &a_file);
    let (factory_id, _, factory) = declaration("makeFirst", b, &b_file);
    let (sink_id, _, sink) = declaration("sinkFirst", b, &b_file);
    let exact = |within: Span, text: &str| {
        let source = map.slice(within).unwrap();
        assert_eq!(source.matches(text).count(), 1);
        let start = within.start() + source.find(text).unwrap();
        map.span(within.source_id(), start, start + text.len())
            .unwrap()
    };
    let source = FactorySource {
        worker,
        factory,
        sink,
        construction: exact(factory, "Guard(\"first\")"),
        literal: exact(factory, "\"first\""),
        invocation: exact(worker, "makeFirst()"),
        sink_call: exact(worker, "sinkFirst(first)"),
    };
    for (authored, declaration) in [(source.invocation, factory_id), (source.sink_call, sink_id)] {
        let [expression] = a_file
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, row)| (row.span() == authored).then_some(id))
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact authored typed call expression");
        };
        let call = typed
            .types()
            .call(UnitExpressionId::new(caller_unit, expression))
            .unwrap();
        assert_eq!(call.target(), UnitCallTarget::Declaration(declaration));
    }
    for actual in [&inputs, &reversed] {
        let (lowered, routes) = observe(|| {
            lower_scalar_unit_with_entry(&map, actual, &names, &environment, &typed, &owned, main)
        });
        let (mut program, entry) = lowered.expect("ordinary straight-line neighbor lowers");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let emitted = |span| {
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one emitted source declaration");
            };
            function
        };
        let [worker, factory, sink] = [source.worker, source.factory, source.sink].map(emitted);
        let first = checked_first(worker, factory, sink, &source)
            .expect("actual source-qualified factory heap owner");
        let original_factory = factory.clone();
        let mut wrong_bytes = original_factory.clone();
        let literal = wrong_bytes
            .instructions
            .iter_mut()
            .find(|inst| inst.origin == Origin::Source(source.literal))
            .unwrap();
        let Operation::StringLiteral { bytes, .. } = &mut literal.operation else {
            panic!("actual literal");
        };
        *bytes = b"other".to_vec();
        assert!(checked_first(worker, &wrong_bytes, sink, &source).is_err());
        let mut wrong_call = worker.clone();
        let invocation = wrong_call
            .instructions
            .iter_mut()
            .find(|inst| inst.origin == Origin::Source(source.invocation))
            .unwrap();
        let Operation::DirectCall { callee, .. } = &mut invocation.operation else {
            panic!("actual factory dispatch");
        };
        *callee = sink.id();
        assert!(
            checked_first(&wrong_call, factory, sink, &source).is_err(),
            "wrong resolved target must fail independently"
        );

        let invocation = wrong_call
            .instructions
            .iter_mut()
            .find(|inst| inst.origin == Origin::Source(source.invocation))
            .unwrap();
        let Operation::DirectCall { callee, .. } = &mut invocation.operation else {
            panic!("actual factory dispatch");
        };
        *callee = factory.id();
        invocation.origin = Origin::Source(source.sink_call);
        assert!(checked_first(&wrong_call, factory, sink, &source).is_err());
        // Real ordinary-verifier-valid payload mutation in the same
        // program, then exact restore. Wrong target above is a separate
        // oracle control, not asserted to be an ordinary-valid program.
        let factory_id = factory.id();
        *program
            .module_mut(factory_id.module())
            .unwrap()
            .function_mut(factory_id)
            .unwrap() = wrong_bytes;
        verify_program(&program).expect("same-type altered literal still ordinary-valid");
        *program
            .module_mut(factory_id.module())
            .unwrap()
            .function_mut(factory_id)
            .unwrap() = original_factory;
        verify_program(&program).expect("restored actual program verifies");
        println!(
            "CF-X03 ordinary-neighbor factory physical owner={first:?}, whole SSA/LLVM verified, actual routes={routes:?}; combined pair not admitted"
        );
    }
}

// This feature is the existing E2 private test-support surface. An explicit
// scoped actual source pair is required; the ordinary API still refuses the
// exact same input when the scope is inactive.
#[cfg(feature = "e2-two-source-test-support")]
#[test]
#[ignore = "private CF-X03 complete actual source-to-SSA pipeline; default still refused"]
fn factory_pair_private_pipeline_uses_actual_completed_receipt() {
    use super::physical::factory::{PairSource, checked_pair};
    use lang_frontend::{
        analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
        ownership_checking::{prepared_resource_refine_view, with_private_factory_pair},
        type_checking::{check_compilation_unit_types, complete_compilation_unit_types},
    };
    let (caller, sibling) = original_sources();
    for reverse in [false, true] {
        let mut files = [("Main.ko", caller.as_str()), ("Sink.ko", sibling.as_str())];
        if reverse {
            files.reverse();
        }
        let mut map = SourceMap::new();
        let mut descriptors = Vec::new();
        let mut actual_sources = Vec::new();
        for (path, text) in files {
            let id = map.add_source(format!("src/{path}"), text).unwrap();
            descriptors.push(UnitSourceDescriptor::new("src", path, id));
            actual_sources.push(id);
        }
        let pair: [lang_frontend::source::SourceId; 2] = actual_sources.try_into().unwrap();
        let (env, types) = standard_environments();
        let snapshot = analyze_unit_names(map, descriptors, env).unwrap();
        let names = snapshot.validated_names().unwrap();
        let inputs = snapshot.inputs();
        let map = snapshot.sources();
        let index = names.names().index();
        let declaration = |name: &str, text: &str| {
            let [row] = index
                .declarations()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && row.name() == name
                        && map.source_text(row.name_span().source_id()) == Ok(text)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact actual source declaration {name}");
            };
            let file = inputs
                .iter()
                .find(|input| input.source_id() == row.name_span().source_id())
                .unwrap()
                .parsed();
            (
                row.id(),
                row.source_unit(),
                file.ast().items().get(row.root()).unwrap().span(),
            )
        };
        let (main, _, _) = declaration("main", &caller);
        let (_, caller_unit, worker) = declaration("work", &caller);
        let (factory_id, _, factory) = declaration("makeFirst", &sibling);
        let (_, sink) = {
            let (_, unit, span) = declaration("sinkFirst", &sibling);
            (unit, span)
        };
        let (_, _, second_sink) = declaration("sinkSecond", &sibling);
        let exact = |within: Span, text: &str| {
            let source = map.slice(within).unwrap();
            assert_eq!(source.matches(text).count(), 1);
            let start = within.start() + source.find(text).unwrap();
            map.span(within.source_id(), start, start + text.len())
                .unwrap()
        };
        let source = FactorySource {
            worker,
            factory,
            sink,
            construction: exact(factory, "Guard(\"first\")"),
            literal: exact(factory, "\"first\""),
            invocation: exact(worker, "makeFirst()"),
            sink_call: exact(worker, "sinkFirst(first)"),
        };
        let pair_source = PairSource {
            factory: source,
            sentinel_formation: exact(worker, "Guard(\"sentinel\")"),
            sentinel_literal: exact(worker, "\"sentinel\""),
            sentinel: {
                let at = exact(worker, "val sentinel");
                map.span(at.source_id(), at.start() + 4, at.end()).unwrap()
            },
            second_formation: exact(worker, "Guard(\"second\")"),
            second_literal: exact(worker, "\"second\""),
            second_sink,
            second_call: exact(worker, "sinkSecond(second)"),
            control: exact(worker, super::INNER),
            condition: {
                let control = exact(worker, super::INNER);
                exact(control, "takeFirst")
            },
            output: exact(worker, "println(\"join\")"),
            output_literal: exact(worker, "\"join\""),
            returned: exact(worker, "return"),
        };
        let analyze = || {
            let raw = check_compilation_unit_types(map, &inputs, names, &types).unwrap();
            complete_compilation_unit_types(map, &inputs, names, &types, &raw).unwrap();
            analyze_basic_unit_ownership(map, &inputs, names, &types, raw)
                .unwrap()
                .into_result()
                .unwrap()
        };
        let (typed, owned) = analyze();
        assert!(
            prepared_resource_refine_view(map, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .is_none()
        );
        let (private_typed, private_owned) = with_private_factory_pair(pair, || {
            let (typed, owned) = analyze();
            assert!(owned.diagnostics().is_empty());
            let view = prepared_resource_refine_view(map, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .expect("actual private completed whole-Unit factory receipt");
            let [proof] = view.callers().values().copied().collect::<Vec<_>>()[..] else {
                panic!("one actual caller receipt");
            };
            let (call, callee) = proof
                .private_factory_acquisition()
                .expect("live exact private scope")
                .expect("exact sealed factory");
            assert_eq!(call.source_unit(), caller_unit);
            assert_eq!(callee, factory_id);
            let (lowered, routes) = observe(|| {
                crate::ssa::unit_lower::lower_prepared_resource_unit(&view, main, false, None)
            });
            let (mut program, entry, formatter) =
                lowered.expect("actual private full paired lowering");
            assert!(formatter.is_none());
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            let module = program.module(entry.module()).unwrap();
            checked_pair(module, &pair_source)
                .expect("actual two-branch factory owner, carrier and lexical cleanup");
            // The actual full paired program must reject a same-type but
            // source-wrong returned factory owner. This altered literal
            // remains valid under the ordinary SSA verifier.
            let original = module
                .functions
                .iter()
                .find(|f| f.origin == Origin::Source(factory))
                .unwrap()
                .clone();
            let id = original.id();
            let mut wrong = original.clone();
            let literal = wrong
                .instructions
                .iter_mut()
                .find(|row| {
                    row.origin == Origin::Source(pair_source.factory.literal)
                        && matches!(row.operation, Operation::StringLiteral { .. })
                })
                .unwrap();
            let Operation::StringLiteral { bytes, .. } = &mut literal.operation else {
                unreachable!();
            };
            *bytes = b"wrong".to_vec();
            *program
                .module_mut(id.module())
                .unwrap()
                .function_mut(id)
                .unwrap() = wrong;
            verify_program(&program).expect("same-type altered literal is ordinary-valid");
            assert!(checked_pair(program.module(id.module()).unwrap(), &pair_source).is_err());
            *program
                .module_mut(id.module())
                .unwrap()
                .function_mut(id)
                .unwrap() = original;
            verify_program(&program).expect("exact actual source restored");
            assert!(routes.get("refine").is_some_and(|rows| {
                rows.iter()
                    .any(|(_, start, end)| *start == worker.start() && *end == worker.end())
            }));
            assert!(!routes.get("compatibility").is_some_and(|rows| {
                rows.iter()
                    .any(|(_, start, end)| *start == worker.start() && *end == worker.end())
            }));
            println!(
                "CF-X03 private full actual pair reverse={reverse} routes={routes:?}; default remains refused"
            );
            (typed, owned)
        });
        // The real prepared ownership and view produced inside the RAII
        // scope must not become an ordinary receipt once the scope expires.
        assert!(
            prepared_resource_refine_view(
                map,
                &inputs,
                names,
                &types,
                &private_typed,
                &private_owned
            )
            .unwrap()
            .is_none()
        );
        let escaped = with_private_factory_pair(pair, || {
            prepared_resource_refine_view(
                map,
                &inputs,
                names,
                &types,
                &private_typed,
                &private_owned,
            )
            .unwrap()
            .expect("actual private view for escape control")
        });
        let assert_consumer_refused = || {
            let Err(error) =
                crate::ssa::unit_lower::lower_prepared_resource_unit(&escaped, main, false, None)
            else {
                panic!("escaped private view cannot emit");
            };
            assert_eq!(
                error.kind,
                crate::ssa::lowering_support::LoweringErrorKind::InvalidModel
            );
        };
        assert_consumer_refused();

        // SourceId Debug intentionally prints only a local sequential index,
        // while actual equality carries the allocator SourceMap owner. A
        // second real map with the same numbered IDs and different bytes
        // cannot reauthorize this already-issued private receipt or view.
        let mut foreign = SourceMap::new();
        let foreign_pair = [
            foreign
                .add_source("other/Main.ko", "fun notMain(): Unit {}")
                .unwrap(),
            foreign
                .add_source("other/Sink.ko", "fun other(): Unit {}")
                .unwrap(),
        ];
        assert_eq!(format!("{foreign_pair:?}"), format!("{pair:?}"));
        assert_ne!(foreign_pair, pair);
        with_private_factory_pair(foreign_pair, || {
            assert!(
                prepared_resource_refine_view(
                    map,
                    &inputs,
                    names,
                    &types,
                    &private_typed,
                    &private_owned
                )
                .unwrap()
                .is_none()
            );
            assert_consumer_refused();
        });
        assert!(
            prepared_resource_refine_view(map, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .is_none()
        );
    }
}
