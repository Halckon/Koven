//! Ordinary-route diagnosis of one historical dynamic Map replacement witness.
use super::{UnitSource, observe};
use crate::{
    native_tests::boxed_enum_tests::unit_source::SourceRejectionKind,
    ssa::{model::Origin, verify::verify_program},
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitClosureCaptureSource},
};

fn original_source() -> String {
    // Consume the actual shared legacy source generator and prelude, not an
    // altered read/print program or a new cleanup-order fixture.
    let support = include_str!("../../../../../lang-frontend/tests/support/closure_safety.rs");
    let prelude = support
        .split_once("const PRELUDE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let generator =
        include_str!("../../../../../lang-frontend/tests/support/map_replacement_shared.rs");
    let template = generator
        .split_once("pub(super) fn replacement_body(")
        .unwrap()
        .1
        .split_once("format!(\n        \"")
        .unwrap()
        .1
        .split_once("\"\n")
        .unwrap()
        .0;
    let body = template
        .replace("{previous}", "key")
        .replace("{component}", "value")
        .replace("{transfer}", "break")
        .replace("{{", "{")
        .replace("}}", "}");
    assert_eq!(
        body,
        "fun run(source: Map<String,String>, flag: Boolean): Unit { for ((key,value) in source) { var saved: () -> Unit = { read(key) }; saved = ({ read(value) }); if (flag) { break }; saved() } }"
    );
    format!("{prelude}{body}\n")
}

#[test]
fn original_map_replacement_break_reports_actual_instance_boundary() {
    let text = original_source();
    for (layout, analyzed) in [
        ("memory", UnitSource::analyze("safety-rebuild.ko", &text)),
        (
            "rooted",
            UnitSource::analyze_rooted("safety-rebuild.ko", &text),
        ),
    ] {
        let unit = match analyzed {
            Ok(unit) => unit,
            Err(error) => {
                match error.kind {
                    SourceRejectionKind::Diagnostics => println!(
                        "map-replacement-instance\t{layout}\tfrontend-rejected\t{:?}\troute=unavailable\tdynamic-instance=unavailable",
                        error.report.diagnostics
                    ),
                    SourceRejectionKind::IncompleteBasicOwnership(recovery) => {
                        println!(
                            "map-replacement-instance\t{layout}\townership-deferred\t{:?}\tmap-iterations={:?}\troute=unavailable\tdynamic-instance=unavailable",
                            recovery.owned.deferred(),
                            recovery.owned.map_iterations()
                        );
                    }
                }
                continue;
            }
        };
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let owned = unit.ownership();
        let span_of = |id: lang_frontend::type_checking::UnitExpressionId| {
            unit.parsed()
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span()
        };
        let [old, new] = ["key", "value"].map(|component| {
            let matches = owned
                .captures()
                .iter()
                .filter(|capture| unit.sources().slice(capture.reference_span()) == Ok(component))
                .collect::<Vec<_>>();
            let [capture] = matches.as_slice() else {
                panic!("unique original capture {component}: {matches:?}");
            };
            assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                panic!("actual captured loop binding");
            };
            assert_eq!(capture.lambda().source_unit(), symbol.source_unit());
            assert_eq!(
                unit.sources().slice(span_of(capture.lambda())).unwrap(),
                format!("{{ read({component}) }}")
            );
            (capture.lambda(), symbol)
        });
        assert_ne!(old.0, new.0);
        assert_ne!(old.1, new.1);
        println!(
            "map-replacement-source\t{layout}\told={old:?}\tnew={new:?}\tcaptures={:?}",
            owned.captures()
        );
        println!(
            "map-replacement-iteration\t{layout}\t{:?}",
            owned.map_iterations()
        );
        let [iteration] = owned.map_iterations() else {
            panic!(
                "one original Map provider: {:?}; deferred={:?}",
                owned.map_iterations(),
                owned.deferred()
            );
        };
        assert_eq!(
            iteration.bindings().map(|binding| binding.symbol()),
            [old.1, new.1]
        );
        println!("map-replacement-deferred\t{layout}\t{:?}", owned.deferred());
        let entry = unit.declaration("run", SymbolKind::Function);
        let origin = Origin::Source(unit.declaration_span(entry));
        let (lowered, routes) = observe(|| unit.lower_entry(entry));
        let (program, function_id) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "map-replacement-instance\t{layout}\tlowering-rejected\t{:?}\tspan={:?}\tpartial-routes={routes:?}\tdynamic-instance=unavailable",
                    error.kind, error.span
                );
                continue;
            }
        };
        verify_program(&program).expect("actual ordinary Unit program must verify");
        let module = program.module(function_id.module()).unwrap();
        let function = module.function(function_id).unwrap();
        assert_eq!(function.origin, origin);
        assert_eq!(
            module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .count(),
            1
        );
        let span = origin.span();
        let key = (function.name.clone(), span.start(), span.end());
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        let route = match completed.as_slice() {
            [] => "unclassified",
            [route] => *route,
            _ => panic!("conflicting actual entry route evidence: {completed:?}"),
        };
        println!(
            "map-replacement-instance\t{layout}\t{route}\t{function_id:?}\t{span:?}\tdynamic-instance=unproven"
        );
        // Actual local typed model, no forced traversal or reconstructed old slot ID.
        // Print types and identity of the entry and source-associated generated
        // functions; distinguish an absent closure construct from an unobserved route.
        for emitted in module.functions.iter().filter(|f| {
            let source = f.origin.span();
            source.source_id() == span.source_id()
                && source.start() >= span.start()
                && source.end() <= span.end()
        }) {
            println!(
                "map-replacement-function\t{}\t{:?}\tentry={:?}",
                emitted.name,
                emitted.origin,
                emitted.entry_block()
            );
            let report_entity = |id| {
                let data = emitted.entity(id);
                let kind = data.and_then(|data| {
                    let ty = data.ty.semantic_type();
                    program.module(ty.module())?.types.get(ty.index())
                });
                println!("map-replacement-entity\t{id:?}\tdata={data:?}\tkind={kind:?}");
            };
            for block in &emitted.blocks {
                println!("map-replacement-block\t{block:?}");
                for &parameter in &block.parameters {
                    report_entity(parameter);
                }
            }
            for instruction in &emitted.instructions {
                println!("map-replacement-inst\t{instruction:?}");
                for &result in &instruction.results {
                    report_entity(result);
                }
            }
        }
        // This diagnostic deliberately cannot replace the historical dynamic
        // formation/address/slot oracle or certify the other five source cases.
    }
}

mod admission_controls;
