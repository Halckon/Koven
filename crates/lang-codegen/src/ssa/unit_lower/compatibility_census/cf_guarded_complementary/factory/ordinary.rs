//! Strict ordinary CF-X03 prepared resource consumer on the exact archived
//! user pair and canonical registered standard sources. This test does not
//! set the private feature authority or claim native Project output.
use super::super::physical::factory::{PairSource, checked_pair};
use super::*;
use crate::ssa::{
    model::{EntityType, LoanKind},
    unit_lower::compatibility_census::canonical_std_graph::register_standard_for_factory_pair,
};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_final_basic_unit_ownership,
        analyze_final_basic_unit_ownership_with_factory_sources, analyze_unit_names,
    },
    ownership_checking::prepared_resource_refine_view,
    type_checking::{check_compilation_unit_types, complete_compilation_unit_types},
};

#[test]
#[ignore = "CF-X03 exact ordinary source pair physical proof pending first actual verification"]
fn factory_pair_ordinary_canonical_sources_preserve_exact_physical_contract() {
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
        let (mut env, mut types) = standard_environments();
        register_standard_for_factory_pair(&mut map, &mut descriptors, &mut env, &mut types);
        let standard = descriptors[2..]
            .iter()
            .map(UnitSourceDescriptor::source_id)
            .collect::<Vec<_>>();
        assert_eq!(standard.len(), 17);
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
        let (main, _, main_span) = declaration("main", &caller);
        let (_, caller_unit, worker) = declaration("work", &caller);
        let (factory_id, _, factory) = declaration("makeFirst", &sibling);
        let (_, _, sink) = declaration("sinkFirst", &sibling);
        let (_, _, second_sink) = declaration("sinkSecond", &sibling);
        let exact = |within: Span, text: &str| {
            let source = map.slice(within).unwrap();
            assert_eq!(source.matches(text).count(), 1);
            let start = within.start() + source.find(text).unwrap();
            map.span(within.source_id(), start, start + text.len())
                .unwrap()
        };
        let whole = map.span(worker.source_id(), 0, caller.len()).unwrap();
        let deinit_span = exact(whole, "deinit() { println(this.label) }");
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
            control: exact(worker, super::super::INNER),
            condition: exact(exact(worker, super::super::INNER), "takeFirst"),
            output: exact(worker, "println(\"join\")"),
            output_literal: exact(worker, "\"join\""),
            returned: exact(worker, "return"),
        };

        // Ordinary unrequested raw analysis is still refused. The explicitly
        // authenticated exact Project pair uses the same final-typed analysis.
        let raw = check_compilation_unit_types(map, &inputs, names, &types).unwrap();
        let final_types = complete_compilation_unit_types(map, &inputs, names, &types, &raw)
            .unwrap()
            .to_owned_receipt();
        let (unrequested, _) =
            analyze_final_basic_unit_ownership(map, &inputs, names, &types, raw, &final_types)
                .unwrap();
        let (typed, owned) = unrequested.into_result().unwrap();
        assert!(
            prepared_resource_refine_view(map, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .is_none()
        );
        let raw = check_compilation_unit_types(map, &inputs, names, &types).unwrap();
        let final_types = complete_compilation_unit_types(map, &inputs, names, &types, &raw)
            .unwrap()
            .to_owned_receipt();
        let (outcome, alternative) = analyze_final_basic_unit_ownership_with_factory_sources(
            map,
            &inputs,
            names,
            &types,
            raw,
            &final_types,
            Some((pair, &standard)),
        )
        .unwrap();
        assert!(alternative.is_none());
        let (typed, owned) = outcome.into_result().unwrap();
        assert!(owned.diagnostics().is_empty());
        let view = prepared_resource_refine_view(map, &inputs, names, &types, &typed, &owned)
            .unwrap()
            .expect("exact ordinary completed factory receipt");
        let [proof] = view.callers().values().copied().collect::<Vec<_>>()[..] else {
            panic!("one actual caller receipt");
        };
        assert_eq!(proof.project_factory_sources(), Some(pair));
        let (call, callee) = proof.factory_acquisition().unwrap().unwrap();
        assert_eq!(call.source_unit(), caller_unit);
        assert_eq!(callee, factory_id);
        let (lowered, routes) = observe(|| {
            crate::ssa::unit_lower::lower_prepared_resource_unit(&view, main, false, None)
        });
        let (mut program, entry, formatter) =
            lowered.expect("actual ordinary full paired lowering");
        assert!(formatter.is_none());
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        checked_pair(module, &pair_source)
            .expect("actual factory owner, carrier, branch polarity and lexical cleanup");
        let actor = |span: Span| {
            let [row] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual actor {span:?}");
            };
            let key = (row.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(completed, ["refine"], "ordinary exact source actor {key:?}");
            row
        };
        let original = actor(factory).clone();
        let id = original.id();
        let resource = original.return_types[0];
        let deinit = actor(deinit_span);
        assert_eq!(module.deinit(resource), Some(deinit.id()));
        assert_eq!(
            deinit.receiver(),
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: resource
            })
        );
        assert!(deinit.instructions.iter().any(|row| matches!(
            row.operation,
            Operation::PrintString { .. }
        ) && row.origin.span().source_id()
            == deinit_span.source_id()));
        assert_eq!(actor(main_span).id(), entry);
        let _ = [actor(worker), actor(sink), actor(second_sink)];
        // The same verifier-valid wrong actual literal must be rejected
        // under ordinary source authority, not only the private feature.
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
            unreachable!()
        };
        *bytes = b"wrong".to_vec();
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = wrong;
        verify_program(&program).expect("same-type altered literal stays SSA-valid");
        assert!(checked_pair(program.module(id.module()).unwrap(), &pair_source).is_err());
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = original;
        verify_program(&program).expect("exact ordinary source restored");
        println!(
            "CF-X03 ordinary full actual pair reverse={reverse} authored=6R/0C/0U; total routes={routes:?}"
        );
    }
}
