//! Ordinary-source controls to distinguish provider, capture and rebinding gates.
use super::{SourceRejectionKind, UnitSource, observe, original_source};
use crate::ssa::{
    model::{ClosureCaptureOperand, EntityId, EntityType, Operation, Origin},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitClosureCaptureSource},
};

fn replace_once(text: &str, old: &str, new: &str) -> String {
    assert_eq!(
        text.matches(old).count(),
        1,
        "actual historical control slice"
    );
    text.replacen(old, new, 1)
}

#[test]
fn map_replacement_provider_and_capture_controls_report_actual_gate_boundaries() {
    let original = original_source();
    let first = "var saved: () -> Unit = { read(key) }; ";
    let second = "saved = ({ read(value) }); ";
    // The original replacement has a separate route oracle. These six
    // positive controls must each keep their actual ordinary Refine route.
    let provider = replace_once(&original, first, "");
    let provider = replace_once(&provider, second, "");
    let provider = replace_once(&provider, "saved()", "read(value)");
    let one_capture = replace_once(&original, second, "");
    let separate = replace_once(
        &original,
        second,
        "val replacement: () -> Unit = ({ read(value) }); ",
    );
    let separate = replace_once(&separate, "saved()", "replacement()");
    for (case, text, captures) in [
        ("provider-direct-read", provider, &[][..]),
        ("single-key-capture", one_capture, &["key"][..]),
        (
            "distinct-local-environments",
            separate,
            &["key", "value"][..],
        ),
    ] {
        assert!(text.contains("for ((key,value) in source)"));
        assert!(text.contains("if (flag) { break }"));
        for rooted in [false, true] {
            let analyzed = if rooted {
                UnitSource::analyze_rooted("safety-rebuild.ko", &text)
            } else {
                UnitSource::analyze("safety-rebuild.ko", &text)
            };
            let unit = match analyzed {
                Ok(unit) => unit,
                Err(error) => {
                    match error.kind {
                        SourceRejectionKind::Diagnostics => println!(
                            "map-admission-control\t{case}\t{rooted}\tfrontend-rejected\t{:?}",
                            error.report.diagnostics
                        ),
                        SourceRejectionKind::IncompleteBasicOwnership(recovery) => println!(
                            "map-admission-control\t{case}\t{rooted}\townership-deferred\t{:?}\tmap-iterations={:?}",
                            recovery.owned.deferred(),
                            recovery.owned.map_iterations()
                        ),
                    }
                    panic!(
                        "positive Map control {case} rooted={rooted} must admit the ordinary Unit frontend"
                    );
                }
            };
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text.as_str())
            );
            let owned = unit.ownership();
            let [iteration] = owned.map_iterations() else {
                panic!("one original Map provider: {:?}", owned.map_iterations());
            };
            let bindings = iteration.bindings();
            let actual = captures
                .iter()
                .map(|component| {
                    let matches: Vec<_> = owned
                        .captures()
                        .iter()
                        .filter(|capture| {
                            unit.sources().slice(capture.reference_span()) == Ok(*component)
                        })
                        .collect();
                    let [capture] = matches.as_slice() else {
                        panic!("unique actual component capture {component}: {matches:?}")
                    };
                    let slot = usize::from(*component == "value");
                    assert_eq!(
                        capture.source(),
                        UnitClosureCaptureSource::Symbol(bindings[slot].symbol())
                    );
                    assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
                    let span = unit
                        .parsed()
                        .ast()
                        .expressions()
                        .get(capture.lambda().expression())
                        .unwrap()
                        .span();
                    (span, *component)
                })
                .collect::<Vec<_>>();
            assert_eq!(owned.captures().len(), captures.len());
            println!(
                "map-admission-control-source\t{case}\t{rooted}\tcaptures={:?}\tmap={iteration:?}\tdrops={:?}\tdeferred={:?}",
                owned.captures(),
                owned.drops(),
                owned.deferred()
            );
            let id = unit.declaration("run", SymbolKind::Function);
            let origin = Origin::Source(unit.declaration_span(id));
            let (lowered, routes) = observe(|| unit.lower_entry(id));
            let (program, entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "map-admission-control\t{case}\t{rooted}\tlowering-rejected\t{:?}\tspan={:?}\ttext={:?}\tpartial={routes:?}\tphysical-formations=unavailable",
                        error.kind,
                        error.span,
                        error.span.map(|span| unit.sources().slice(span))
                    );
                    panic!(
                        "positive Map control {case} rooted={rooted} must lower through the ordinary Unit entry"
                    );
                }
            };
            verify_program(&program).expect("actual ordinary Unit control must verify");
            crate::llvm::render_verified_program(&program)
                .expect("actual ordinary Unit control LLVM");
            let module = program.module(entry.module()).unwrap();
            let function = module.function(entry).unwrap();
            assert_eq!(function.origin, origin);
            let span = origin.span();
            let key = (function.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(
                completed,
                ["refine"],
                "positive Map control {case} rooted={rooted} must record one actual Refine route for the entry"
            );
            let route = completed[0];
            println!("map-admission-control\t{case}\t{rooted}\t{route}\t{entry:?}\t{span:?}");
            // Route identity + real operations are useful even where the old
            // formation was optimized out. Do not infer same-slot identity
            // or a successful layout-changing assignment from these controls.
            let mut source_formations = Vec::new();
            for inst in &function.instructions {
                println!("map-admission-inst\t{inst:?}");
                if let Operation::ClosureConstruct {
                    closure,
                    thunk,
                    captures,
                } = &inst.operation
                {
                    let [EntityId::Value(owner)] = inst.results.as_slice() else {
                        panic!("one actual environment owner")
                    };
                    assert_eq!(
                        function.entity(EntityId::Value(*owner)).unwrap().ty,
                        EntityType::Value(*closure)
                    );
                    let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                        panic!("exact one shared physical capture")
                    };
                    let thunk_fn = program
                        .module(thunk.module())
                        .unwrap()
                        .function(*thunk)
                        .unwrap();
                    let definition = function
                        .instructions
                        .iter()
                        .filter(|op| op.results.contains(&EntityId::Loan(*loan)))
                        .collect::<Vec<_>>();
                    let candidate = actual.iter().find(|(span, _)| *span == inst.origin.span());
                    if let Some((span, component)) = candidate {
                        assert!(
                            !source_formations.contains(span),
                            "unique actual formation {component}"
                        );
                        source_formations.push(*span);
                    }
                    println!(
                        "map-admission-formation\t{case}\t{rooted}\tcomponent={:?}\towner={owner:?}\tlayout={closure:?}\tthunk={thunk:?}\tthunk-source={:?}\tcapture={loan:?}\tdef={definition:?}",
                        candidate.map(|(_, component)| *component),
                        thunk_fn.origin
                    );
                }
            }
            for block in &function.blocks {
                println!("map-admission-block\t{block:?}");
            }
            println!(
                "map-admission-controls-formations\t{case}\t{rooted}\tobserved={source_formations:?}\texpected-formed-source-captures={actual:?}"
            );
            // These positive controls prove their own routes, not the
            // original layout-changing replacement or a general dynamic instance.
        }
    }
}
