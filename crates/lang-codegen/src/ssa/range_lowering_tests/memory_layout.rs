use super::*;

// Historical `single` test names and labels identify this original source layout,
// not a legacy checker. Never replace it with the separate provider/consumer arm.
pub(in crate::ssa) fn memory_unit(consumer: &str) -> Program {
    memory_unit_roots(consumer, false).0
}

pub(in crate::ssa) fn memory_unit_llvm(consumer: &str) -> Program {
    memory_unit_with_entry(consumer).0
}

pub(in crate::ssa) fn memory_unit_with_entry(consumer: &str) -> (Program, FunctionId) {
    memory_unit_roots(consumer, true)
}

fn memory_unit_roots(consumer: &str, check_llvm: bool) -> (Program, FunctionId) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::{
        name_resolution::{SourceUnitKey, SymbolKind},
        parser::{Item, NameMarker},
    };

    let text = format!(
        "{}\n{consumer}",
        include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
            .strip_prefix("package koven.algorithms\n")
            .unwrap()
    );
    let analysis =
        UnitSource::analyze_with_type_environment("trusted.ko", &text, |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        })
        .unwrap_or_else(|error| panic!("original trusted Range admission: {error:?}"));
    analysis.assert_frontend_clean();
    let parsed = analysis.parsed();
    let index = analysis.names().names().index();
    let [source] = index.source_units() else {
        panic!("one original MemoryDocument");
    };
    assert_eq!(source.key(), &SourceUnitKey::MemoryDocument);
    assert_eq!(source.source_id(), parsed.source_id());
    assert_eq!(
        analysis.sources().source_name(source.source_id()).unwrap(),
        "trusted.ko"
    );
    assert_eq!(
        analysis.sources().source_text(source.source_id()).unwrap(),
        text
    );
    let main = analysis.declaration("main", SymbolKind::Function);
    let mut main_program = None;
    let mut function_roots = 0;

    // The old whole-file lowerer admitted every non-generic top-level function,
    // including uncalled consume/read helpers. Each root keeps that obligation
    // in an independent Program; these Programs are not one cross-function graph.
    for root in parsed.roots() {
        let node = parsed.ast().items().get(*root).unwrap();
        let mut item = node.payload();
        while let Item::Modified { declaration, .. } = item {
            item = parsed.ast().items().get(*declaration).unwrap().payload();
        }
        let Item::Function {
            name: NameMarker::Present(name),
            type_parameters,
            ..
        } = item
        else {
            continue;
        };
        function_roots += 1;
        let declarations = index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.root() == *root
                    && declaration.source_unit() == source.id()
                    && declaration.kind() == SymbolKind::Function
            })
            .collect::<Vec<_>>();
        let [declaration] = declarations.as_slice() else {
            panic!("one actual declaration for original function root {root:?}");
        };
        assert_eq!(declaration.package(), source.package());
        assert_eq!(declaration.name_span(), *name);
        assert_eq!(name.source_id(), source.source_id());
        let span = analysis.declaration_span(declaration.id());
        assert_eq!(span, node.span());
        let signature = analysis
            .types()
            .signatures()
            .declaration(declaration.id())
            .and_then(|signature| signature.callable())
            .expect("original function has a same-analysis callable signature");
        assert_eq!(signature.name_span(), *name);
        assert_eq!(signature.type_parameters().len(), type_parameters.len());
        // Generic library templates stay in complete FE/ownership admission.
        // Their codegen is witnessed only by real reachable concrete instances.
        if !signature.type_parameters().is_empty() {
            assert_ne!(declaration.id(), main);
            continue;
        }
        let (program, entry) = analysis
            .lower_entry(declaration.id())
            .unwrap_or_else(|error| {
                panic!(
                    "original Range root {}: {error:?}: {:?}",
                    declaration.name(),
                    error
                        .span
                        .and_then(|span| analysis.sources().slice(span).ok())
                )
            });
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        verify_program(&program).unwrap();
        // Preserve original whole-file LLVM obligations, including uncalled roots,
        // without widening SSA-only or verifier-negative admission.
        if check_llvm {
            crate::llvm::render_verified_program(&program).unwrap();
        }
        if declaration.id() == main {
            assert!(main_program.replace((program, entry)).is_none());
        }
    }
    assert_eq!(
        function_roots,
        index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.source_unit() == source.id()
                    && declaration.kind() == SymbolKind::Function
            })
            .count(),
        "every original top-level function is accounted for"
    );
    main_program.expect("the unique original non-generic main was lowered")
}
