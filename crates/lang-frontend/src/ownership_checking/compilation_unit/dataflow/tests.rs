use crate::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{check_compilation_unit_types, standard_environments},
};

pub(super) mod borrow_binding_origin_probe;
pub(super) mod selected_capture_probe;

use super::{OwnershipCheckingError, collect_construction_descriptors};

fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(name, text).expect("unique source");
    let lexed = lex(sources, source).expect("lexing succeeds internally");
    let parsed = parse_file(sources, &lexed).expect("parsing succeeds internally");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (source, parsed)
}

#[test]
fn duplicate_construction_descriptor_is_rejected_before_dataflow() {
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/source.ko",
        "package p\nclass Resource {}\nfun build(): Unit { val result = Resource() }",
    );
    let inputs = [SourceUnitInput::new("root", "p/source.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).expect("valid unit input");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .expect("name resolution succeeds internally")
        .validate()
        .expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("type checking succeeds internally")
        .validate()
        .expect("valid types");
    let descriptor = typed.types().constructions()[0].clone();

    let error = collect_construction_descriptors(
        &[descriptor.clone(), descriptor],
        names.names().index().source_units().len(),
    )
    .expect_err("duplicate construction locator must fail before body traversal");

    assert!(matches!(
        error,
        OwnershipCheckingError::InvalidUnitConstruction { .. }
    ));
}

thread_local! {
    static ITERATION_ENTRIES: std::cell::RefCell<Option<Vec<crate::type_checking::UnitStatementId>>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn record_iteration_entry(statement: crate::type_checking::UnitStatementId) {
    ITERATION_ENTRIES.with_borrow_mut(|entries| {
        if let Some(entries) = entries {
            entries.push(statement);
        }
    });
}

#[test]
fn original_nested_iteration_origins_visit_each_provider_once_in_unit() {
    const DEPTH: usize = 12;
    // Byte-identical to the old Single fixed-point work-bound fixture.
    let text = format!(
        "fun run(flags: List<Boolean>) {{ {} {} }}",
        "for (_ in flags) { ".repeat(DEPTH),
        "} ".repeat(DEPTH)
    );
    for rooted in [false, true] {
        let fixture =
            super::super::formed_tests::Fixture::standard_source("nested-origin.ko", &text, rooted);
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                ITERATION_ENTRIES.with_borrow_mut(|entries| entries.take());
            }
        }
        assert!(
            ITERATION_ENTRIES
                .with_borrow_mut(|entries| entries.replace(Vec::new()))
                .is_none()
        );
        let _reset = Reset;
        let owned = fixture.shared();
        let entries = ITERATION_ENTRIES.with_borrow_mut(|entries| entries.take().unwrap());
        assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
        let providers = owned
            .iterations()
            .iter()
            .map(|plan| plan.descriptor().statement())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(providers.len(), DEPTH);
        assert_eq!(
            entries.len(),
            DEPTH,
            "reachable headers must not be revisited"
        );
        assert_eq!(
            entries
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
            providers
        );
        assert!(owned.validate().is_ok());
    }
}
