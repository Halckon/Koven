//! SPEC-0323: ordinary source through raw typing and final completion only.
//! No ownership, codegen, native execution, phase-product mutation, or injected facts.
use super::*;
use lang_frontend::{
    diagnostic::Diagnostic,
    source::Span,
    type_checking::{FinalTypeAdmissionError, complete_compilation_unit_types},
};

struct Observation {
    mode: &'static str,
    original: Vec<Diagnostic>,
    deferred: Vec<(Span, String)>,
    result: Result<(), FinalTypeAdmissionError>,
}

fn collect_unit(
    sources: &SourceMap,
    file: &ParsedFile,
    environment: &lang_frontend::name_resolution::NameEnvironment,
    types: &lang_frontend::type_checking::TypeEnvironment,
    input: SourceUnitInput<'_>,
    mode: &'static str,
) -> Observation {
    let inputs = [input];
    let index = index_compilation_unit(sources, &inputs).expect("unit index");
    let names = resolve_compilation_unit_names(sources, &inputs, &index, environment)
        .expect("unit names")
        .validate()
        .expect("valid unit names");
    let unit = names.names().index().source_units()[0].id();
    let typed =
        check_compilation_unit_types(sources, &inputs, &names, types).expect("unit raw types");
    let original = typed.diagnostics().to_vec();
    let deferred = file
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            if matches!(
                typed
                    .expression_type(UnitExpressionId::new(unit, id))
                    .and_then(|ty| typed.types().get(ty)),
                Some(UnitTypeKind::Deferred(_))
            ) {
                Some((node.span(), sources.slice(node.span()).unwrap().to_owned()))
            } else {
                None
            }
        })
        .collect();
    let result =
        complete_compilation_unit_types(sources, &inputs, &names, types, &typed).map(|_| ());
    assert_eq!(typed.diagnostics(), original);
    Observation {
        mode,
        original,
        deferred,
        result,
    }
}

fn collect(text: &str) -> (SourceMap, [Observation; 2]) {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "main.ko", text);
    let (environment, types) = standard_environments();
    let observations = [
        collect_unit(
            &sources,
            &file,
            &environment,
            &types,
            SourceUnitInput::memory_document(source, &file),
            "unit-memory",
        ),
        collect_unit(
            &sources,
            &file,
            &environment,
            &types,
            SourceUnitInput::new("root", "main.ko", source, &file),
            "unit-rooted",
        ),
    ];
    // Collect both real frontend outcomes before an expected-positive assertion can fail.
    for entry in &observations {
        eprintln!(
            "{} deferred={:?} original={:?} final={:?}",
            entry.mode, entry.deferred, entry.original, entry.result
        );
    }
    (sources, observations)
}

fn assert_deferred_source_diagnostic(
    sources: &SourceMap,
    entry: &Observation,
    expected: (usize, usize, &str),
) {
    assert!(
        !entry.deferred.is_empty(),
        "{} must retain unresolved raw obligations",
        entry.mode
    );
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = &entry.result else {
        panic!(
            "{} must reject with source diagnostics, not Internal or Ok: {:?}",
            entry.mode, entry.result
        );
    };
    assert_eq!(
        diagnostics.len(),
        1,
        "only the independent root survives: {diagnostics:?}"
    );
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic.code().to_string(), "L0165");
    let span = diagnostic.primary_span();
    assert_eq!((span.start(), span.end()), (expected.0, expected.1));
    assert_eq!(sources.slice(span), Ok(expected.2));
    assert!(entry.deferred.iter().any(|(raw_span, _)| *raw_span == span));
    for old in &entry.original {
        assert!(
            diagnostics.contains(old),
            "original diagnostic disappeared: {old:?}"
        );
    }
    for diagnostic in diagnostics {
        assert_eq!(
            sources.source_name(diagnostic.primary_span().source_id()),
            Ok("main.ko")
        );
        assert!(!sources.slice(diagnostic.primary_span()).unwrap().is_empty());
    }
}

fn check_companion(text: &str) {
    let (_, entries) = collect(text);
    for entry in entries {
        assert!(
            entry.deferred.is_empty(),
            "{} must be fully typed",
            entry.mode
        );
        assert!(entry.original.is_empty(), "{}", entry.mode);
        entry.result.expect("existing Unit companion completion");
    }
}

fn check_result(text: &str, start: usize) {
    let (sources, entries) = collect(text);
    for entry in &entries {
        assert_deferred_source_diagnostic(&sources, entry, (start, start + 9, "parse(n)?"));
    }
}

#[test]
fn original_companion_completes_in_both_unit_layouts() {
    check_companion(include_str!(
        "../fixtures/final-admission-static-recovery-0323/p28_companion.ko"
    ));
}
#[test]
fn minimal_companion_completes_in_both_unit_layouts() {
    check_companion(include_str!(
        "../fixtures/final-admission-static-recovery-0323/companion_minimal.ko"
    ));
}
#[test]
fn original_result_propagation_preserves_source_rejections() {
    check_result(
        include_str!("../fixtures/final-admission-static-recovery-0323/p16_result_q.ko"),
        185,
    );
}
#[test]
fn minimal_result_propagation_preserves_source_rejections() {
    check_result(
        include_str!("../fixtures/final-admission-static-recovery-0323/result_minimal.ko"),
        155,
    );
}

fn assert_original_errors(text: &str) {
    let (sources, entries) = collect(text);
    for entry in entries {
        assert!(
            !entry.original.is_empty(),
            "ordinary source must publish a real original error"
        );
        let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = entry.result else {
            panic!(
                "{} must fail closed with original source diagnostics",
                entry.mode
            );
        };
        assert_eq!(
            diagnostics, entry.original,
            "retain complete diagnostics including labels/details"
        );
        for old in &entry.original {
            assert!(!sources.slice(old.primary_span()).unwrap().is_empty());
        }
    }
}
#[test]
fn dynamic_receiver_real_value_error_is_not_hidden() {
    assert_original_errors("fun main(): Unit { val bad = true + false; bad.fooBar() }");
}
#[test]
fn static_constructor_real_argument_error_is_not_hidden() {
    assert_original_errors("value class P(val n: Int)\nfun main(): Unit { val p = P(true) }");
}

#[test]
fn unresolved_static_member_without_call_keeps_its_own_root() {
    let text = "class P(val n: Int)\nfun main(): Unit { val x = P.unknown }";
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "main.ko", text);
    let (environment, _) = standard_environments();
    let root = expression(&sources, &file, "P.unknown");
    assert_eq!(
        sources.slice(file.ast().expressions().get(root).unwrap().span()),
        Ok("P.unknown")
    );
    for input in [
        SourceUnitInput::memory_document(source, &file),
        SourceUnitInput::new("root", "main.ko", source, &file),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("unit index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("unit names infrastructure");
        let [diagnostic] = names.diagnostics() else {
            panic!("one qualified-name error: {:?}", names.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0080");
        assert_eq!(diagnostic.message(), "unresolved qualified name");
        assert_eq!(
            diagnostic.primary_span(),
            sources.span(source, 49, 56).unwrap()
        );
        assert_eq!(sources.slice(diagnostic.primary_span()), Ok("unknown"));
        assert!(names.validate().is_err());
    }
}

#[test]
fn local_value_shadowing_type_keeps_real_operand_diagnostic() {
    assert_original_errors(
        "class P(val n: Int)\nfun main(): Unit { val P = true + false; P.fooBar() }",
    );
}
