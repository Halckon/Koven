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
fn deferred_box_call_checks_and_retires_exact_shared_backing_loan_without_publication() {
    use super::{ActiveLoanOwner, ActiveLoanTarget, LoanKind, UnitExpressionId};

    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/box.ko",
        "package p\nenum class Resource { End, Link(tail: Box<Resource>) }\nfun inspect(value: Resource): Int = 1\nfun inspectBox(box: Box<Resource>): Int = inspect(box.value)",
    );
    let inputs = [SourceUnitInput::new("root", "p/box.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    let source_unit = names.names().index().source_units()[0].id();
    let expression = |text| {
        let (id, _) = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()) == Ok(text))
            .unwrap();
        UnitExpressionId::new(source_unit, id)
    };
    let call = expression("inspect(box.value)");
    let argument = expression("box.value");
    let (receiver, payload) = typed
        .deferred_box_payload_read(argument)
        .expect("valid Box receiver with deferred payload access");
    assert_eq!(
        typed.copyability(payload),
        crate::type_checking::Copyability::MoveOnly
    );
    let (declaration, selected) = typed
        .deferred_box_shared_call(call)
        .expect("exact shared candidate");
    assert_eq!(selected, argument);
    assert!(typed.call(call).is_none());

    let (checked, retired) = borrow_binding_origin_probe::capture_retired_call_loans(|| {
        super::super::analysis::analyze(
            &sources,
            &inputs,
            names.names(),
            &type_environment,
            &typed,
            false,
        )
        .unwrap()
    });
    let [loan] = retired.as_slice() else {
        panic!("one transient Box owner loan, got {retired:?}");
    };
    assert_eq!(loan.owner, ActiveLoanOwner::Call(call));
    assert_eq!(loan.kind, LoanKind::Shared);
    let ActiveLoanTarget::Place(backing) = &loan.target else {
        panic!("the Box owns its payload");
    };
    assert!(backing.is_root());
    let fact = checked
        .observed_box_shared_argument(&typed, call)
        .expect("completion proof for the exact checked shared backing");
    assert_eq!(fact.call(), call);
    assert_eq!(fact.argument(), argument);
    assert_eq!(fact.receiver(), receiver);
    assert_eq!(fact.declaration(), declaration);
    assert_eq!(fact.payload(), payload);
    assert_eq!(fact.backing(), backing);
    assert!(
        crate::ownership_checking::UnitLoweringFacts::box_shared_argument(&checked, call).is_none()
    );
    let new_analysis =
        check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert!(
        checked
            .observed_box_shared_argument(&new_analysis, call)
            .is_none()
    );
    assert!(
        checked
            .loans()
            .iter()
            .all(|published| published.call() != call)
    );
}

#[test]
fn ordinary_box_shared_argument_proves_selected_enum_field() {
    use crate::{
        ownership_checking::{UnitLoweringFacts, check_compilation_unit_ownership},
        type_checking::{UnitExpressionId, complete_compilation_unit_types},
    };

    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/box.ko",
        r#"package p
enum class Chain { End, Link(tail: Box<Chain>) }
fun length(chain: Chain): Int = when (chain) {
    is Chain.End -> 0
    is Chain.Link -> length(chain.tail.value)
}"#,
    );
    let inputs = [SourceUnitInput::new("root", "p/box.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &raw)
        .expect("narrow selected Box argument types are complete");
    let typed = raw.validate().unwrap();
    let checked =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("ordinary ownership analysis");
    assert!(
        checked.diagnostics().is_empty(),
        "{:?}",
        checked.diagnostics()
    );
    let source_unit = names.names().index().source_units()[0].id();
    let expression = |text| {
        let (id, _) = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()) == Ok(text))
            .unwrap();
        UnitExpressionId::new(source_unit, id)
    };
    let call = expression("length(chain.tail.value)");
    let fact = UnitLoweringFacts::box_shared_argument(&checked, call)
        .expect("ordinary exact shared completion");
    assert_eq!(fact.argument(), expression("chain.tail.value"));
    assert_eq!(fact.receiver(), expression("chain.tail"));
    assert!(
        fact.backing()
            .as_field_path()
            .is_some_and(|fields| fields.len() == 1)
    );
    assert!(UnitLoweringFacts::box_shared_argument(&checked, fact.argument()).is_none());
}

#[test]
fn deferred_box_payload_cannot_be_moved_out_of_its_owner() {
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/box.ko",
        "package p\nenum class Resource { End, Link(tail: Box<Resource>) }\nfun extract(box: Box<Resource>): Resource { return box.value }",
    );
    let inputs = [SourceUnitInput::new("root", "p/box.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    let source_unit = names.names().index().source_units()[0].id();
    let (projection, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| sources.slice(node.span()) == Ok("box.value"))
        .unwrap();
    let (_, payload) = typed
        .deferred_box_payload_read(super::UnitExpressionId::new(source_unit, projection))
        .expect("valid Box receiver with deferred payload access");
    assert_eq!(
        typed.copyability(payload),
        crate::type_checking::Copyability::MoveOnly
    );
    let checked = super::super::analysis::analyze(
        &sources,
        &inputs,
        names.names(),
        &type_environment,
        &typed,
        false,
    )
    .unwrap();
    assert!(
        checked.diagnostics().iter().any(|diagnostic| {
            diagnostic.message() == "cannot move a non-Copyable payload out of Box.value"
                && sources.slice(diagnostic.primary_span()) == Ok("value")
        }),
        "{:?}",
        checked.diagnostics()
    );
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
