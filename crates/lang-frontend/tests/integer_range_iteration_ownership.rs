//! Ordinary source through complete admission and ownership; no program execution.
use lang_frontend::{
    diagnostic::{Diagnostic, DiagnosticCodeCatalog, Severity},
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        CompilationUnitOwnership, IterationSource, OwnershipBindingKind,
        UnitIterationCleanupAction, check_compilation_unit_ownership,
    },
    parser::parse_file,
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, IterationProvider, ParameterMode, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

fn checked(text: &str) -> (SourceMap, SourceId, [CompilationUnitOwnership; 2]) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("iteration.ko", text).unwrap();
    let lexed = lex(&sources, source).unwrap();
    assert!(lexed.diagnostics().is_empty());
    let file = parse_file(&sources, &lexed).unwrap();
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let (environment, types) = standard_environments();
    let units = [
        SourceUnitInput::new("root", "iteration.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ]
    .map(|input| {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed).unwrap();
        let typed = typed.validate().unwrap();
        let unit =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if unit.diagnostics().is_empty() {
            unit.clone().validate().unwrap();
        }
        unit
    });
    (sources, source, units)
}

fn assert_numeric(units: &[CompilationUnitOwnership], endpoint: BuiltinType, bindings: usize) {
    assert_eq!(units.len(), 2, "rooted and MemoryDocument Unit");
    for unit in units {
        assert_eq!(unit.iterations().len(), 1);
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
        for plan in unit.iterations().iter() {
            assert_eq!(plan.descriptor().delivery(), ParameterMode::Value);
            assert_eq!(
                plan.descriptor().provider(),
                IterationProvider::NumericRange(endpoint)
            );
            assert_eq!(plan.bindings().len(), bindings);
            assert_eq!(
                plan.source_kind(),
                &IterationSource::OwnedSnapshot(plan.descriptor().source())
            );
            assert!(plan.source().is_none());
            assert!(
                plan.bindings()
                    .iter()
                    .all(|b| b.kind() == OwnershipBindingKind::Owned)
            );
            assert!(plan.exits().iter().all(|e| !e.actions().contains(
                &UnitIterationCleanupAction::EndSource(plan.descriptor().statement())
            )));
            assert!(!plan.exits().is_empty());
        }
    }
}

#[test]
fn numeric_snapshots_allow_owned_items_source_reassignment_and_local_cleanup() {
    for (range, integer, endpoint) in [
        ("IntRange", "Int", BuiltinType::Int),
        ("LongRange", "Long", BuiltinType::Long),
    ] {
        for body in [
            "val copy = item; return copy".to_owned(),
            "current = replacement; val copy = item".to_owned(),
            "val held = \"held\".clone(); println(held); continue".to_owned(),
            "val held = \"held\".clone(); println(held); break".to_owned(),
        ] {
            let text = format!(
                "fun entry(input: {range}, replacement: {range}, fallback: {integer}): {integer} {{ var current = input; for (item in current) {{ {body} }}; return fallback }}"
            );
            assert_numeric(&checked(&text).2, endpoint, 1);
        }
        let text = format!("fun entry(input: {range}): Unit {{ for (_ in input) {{}} }}");
        assert_numeric(&checked(&text).2, endpoint, 0);
    }
}

#[test]
fn numeric_inner_loop_preserves_outer_container_borrow() {
    let text = "fun consume(own values: Array<Int>): Unit {}\nfun entry(values: Array<Int>, range: IntRange): Unit { for (outer in values) { for (inner in range) { consume(values) } } }";
    let (sources, source, unit) = checked(text);
    assert_eq!(sources.source_text(source), Ok(text));
    let primary_start = text.rfind("values").unwrap();
    let primary = sources
        .span(source, primary_start, primary_start + "values".len())
        .unwrap();
    let loan_start = text.find("in values").unwrap() + "in ".len();
    let loan = sources
        .span(source, loan_start, loan_start + "values".len())
        .unwrap();
    let parameter_text = "own values: Array<Int>";
    let parameter_start = text.find(parameter_text).unwrap();
    let parameter = sources
        .span(
            source,
            parameter_start,
            parameter_start + parameter_text.len(),
        )
        .unwrap();
    let catalog = DiagnosticCodeCatalog::try_new(&["L0135"]).unwrap();
    let mut expected_unit = Diagnostic::new(
        &sources,
        Severity::Error,
        catalog.resolve("L0135").unwrap(),
        "move conflicts with an active loan",
        primary,
    )
    .unwrap();
    expected_unit
        .add_label(&sources, loan, "conflicting loan starts here")
        .unwrap();
    expected_unit
        .add_label(&sources, parameter, "selected parameter declared here")
        .unwrap();
    for owned in &unit {
        assert_eq!(owned.diagnostics().len(), 1);
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
        assert_eq!(owned.diagnostics(), std::slice::from_ref(&expected_unit));
        assert!(owned.iterations().is_empty());
        assert!(owned.drops().is_empty());
        assert!(owned.deferred().is_empty());
        assert!(owned.clone().validate().is_err());
    }
    assert_eq!(
        unit[0].diagnostics(),
        unit[1].diagnostics(),
        "rooted and MemoryDocument Unit"
    );
}
