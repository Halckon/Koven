//! SPEC-0319: raw/base contracts that the new final qualification must preserve.
//! These source-only controls do not themselves claim final admission succeeds.

use lang_frontend::{
    ast::ExpressionId,
    lexer::lex,
    name_resolution::{
        SourceUnitId, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, CompilationUnitTypes, DeferredReason, UnitExpressionId, UnitTypeKind,
        check_compilation_unit_types, standard_environments,
    },
};

#[path = "final_type_admission/pending_iteration_source.rs"]
mod pending_iteration_source;

const FROZEN: &[(&str, &str, Option<DeferredReason>)] = &[
    (
        include_str!("fixtures/final-type-admission-0319/r01_bogus_member.ko"),
        "a.fooBar()",
        Some(DeferredReason::MemberAccess),
    ),
    (
        include_str!("fixtures/final-type-admission-0319/r02_bogus_member_str.ko"),
        "s.length",
        Some(DeferredReason::MemberAccess),
    ),
    (
        include_str!("fixtures/final-type-admission-0319/p34_for_range.ko"),
        "0..<5",
        None, // Range values and their numeric for provider are resolved.
    ),
    (
        include_str!("fixtures/final-type-admission-0319/s04_question_on_nullable.ko"),
        "x?",
        Some(DeferredReason::ErrorPropagation),
    ),
];

fn parsed(sources: &mut SourceMap, path: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(path, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    assert!(lexed.diagnostics().is_empty(), "{:?}", lexed.diagnostics());
    let file = parse_file(sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    (source, file)
}

fn expression(sources: &SourceMap, file: &ParsedFile, text: &str) -> ExpressionId {
    let matches = file
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| (sources.slice(node.span()) == Ok(text)).then_some(id))
        .collect::<Vec<_>>();
    assert_eq!(matches.len(), 1, "unique expression: {text}");
    matches[0]
}

fn with_unit_types(
    text: &str,
    mut check: impl FnMut(&SourceMap, &ParsedFile, &CompilationUnitTypes, SourceUnitId),
) {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "main.ko", text);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "main.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("unit names")
            .validate()
            .expect("valid unit names");
        let unit_id = names.names().index().source_units()[0].id();
        let unit = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .expect("unit raw types");
        check(&sources, &file, &unit, unit_id);
    }
}

#[test]
fn frozen_probe_roots_preserve_raw_deferred_recovery() {
    for &(text, root, reason) in FROZEN {
        for constants in [false, true] {
            let input = if constants {
                format!("const val PREFIX: Int = 1\n{text}")
            } else {
                text.to_owned()
            };
            with_unit_types(&input, |sources, file, unit, unit_id| {
                let Some(reason) = reason else {
                    let id = expression(sources, file, root);
                    assert_eq!(
                        unit.expression_type(UnitExpressionId::new(unit_id, id))
                            .and_then(|ty| unit.types().get(ty)),
                        Some(&UnitTypeKind::Builtin(BuiltinType::IntRange))
                    );
                    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
                    if constants {
                        unit.clone()
                            .validate_constants()
                            .expect("numeric for with const prefix");
                    } else {
                        unit.clone()
                            .validate()
                            .expect("numeric for ordinary qualification");
                    }
                    return;
                };
                assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
                let root = expression(sources, file, root);
                assert_eq!(
                    unit.expression_type(UnitExpressionId::new(unit_id, root))
                        .and_then(|ty| unit.types().get(ty)),
                    Some(&UnitTypeKind::Deferred(reason)),
                );
                // Base/constant qualifications keep their published meaning. Neither is final.
                if constants {
                    assert!(unit.clone().validate().is_err());
                    assert!(unit.clone().validate_constants().is_ok());
                } else {
                    assert!(unit.clone().validate().is_ok());
                }
            });
        }
    }
}

const VALID_ROLES: &str = "value class Item(val n: Int)\n\
        fun identity(n: Int): Int = n\n\
        fun <T: Any> symbolic(value: T): T = value\n\
        fun invoke(f: (Int) -> Int): Int = f(1)\n\
        fun stop(): Nothing = error(\"stop\")\n\
        fun main(): Unit {\n\
            var n: Int = 0\n\
            n = identity(1)\n\
            val item = Item(n)\n\
            val text = \"ok\".clone()\n\
            val bits = n.inv()\n\
            val array = Array<Int>(2, { index -> index })\n\
            val list = List<Int>(2, { index -> index })\n\
            val mutable = MutableList<Int>()\n\
            val count = list.size\n\
            println(text)\n\
        }";

#[test]
fn resolved_roles_and_symbolic_types_keep_raw_value_facts() {
    let text = VALID_ROLES;
    with_unit_types(text, |sources, file, unit, unit_id| {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        for (text, builtin) in [
            ("identity(1)", BuiltinType::Int),
            ("f(1)", BuiltinType::Int),
            ("\"ok\".clone()", BuiltinType::String),
            ("n.inv()", BuiltinType::Int),
            ("list.size", BuiltinType::Int),
            ("println(text)", BuiltinType::Unit),
            ("error(\"stop\")", BuiltinType::Nothing),
        ] {
            let id = expression(sources, file, text);
            assert_eq!(
                unit.expression_type(UnitExpressionId::new(unit_id, id))
                    .and_then(|ty| unit.types().get(ty)),
                Some(&UnitTypeKind::Builtin(builtin)),
                "unit {text}"
            );
        }
        let local = |text| expression(sources, file, text);
        let qualified = |text| UnitExpressionId::new(unit_id, local(text));
        assert!(unit.call(qualified("identity(1)")).is_some());
        assert!(unit.construction(qualified("Item(n)")).is_some());
        assert!(unit.string_operation(qualified("\"ok\".clone()")).is_some());
        assert!(unit.integer_operation(qualified("n.inv()")).is_some());
        assert!(unit.container_size(qualified("list.size")).is_some());
        for constructor in [
            "Array<Int>(2, { index -> index })",
            "List<Int>(2, { index -> index })",
            "MutableList<Int>()",
        ] {
            assert!(
                unit.container_construction(qualified(constructor))
                    .is_some()
            );
        }
        assert!(matches!(
            unit.expression_type(qualified("value"))
                .and_then(|ty| unit.types().get(ty)),
            Some(UnitTypeKind::TypeParameter(_))
        ));
        assert_eq!(
            unit.expression_type(qualified("n = identity(1)"))
                .and_then(|ty| unit.types().get(ty)),
            Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        );
        assert!(unit.assignment(qualified("n = identity(1)")).is_some());
        assert!(unit.clone().validate().is_ok());
    });
}

#[test]
fn existing_root_errors_do_not_cascade_through_calls_or_iteration() {
    let text = "// 中文使字节偏移不同于字符偏移\n\
        fun take(n: Int): Int = n\n\
        fun bad(): Int = take((true + false)!!)\n\
        fun iterate(): Unit { for (_ in true + false) {} }\n\
        fun good(): Long = 2L";
    with_unit_types(text, |sources, file, unit, unit_id| {
        let expected = text
            .match_indices('+')
            .map(|(start, _)| (start, start + 1))
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 2);
        let diagnostics = unit.diagnostics();
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        for (diagnostic, &(start, end)) in diagnostics.iter().zip(&expected) {
            assert_eq!(diagnostic.code().to_string(), "L0085");
            assert_eq!(
                (
                    diagnostic.primary_span().start(),
                    diagnostic.primary_span().end()
                ),
                (start, end)
            );
            assert_eq!(sources.slice(diagnostic.primary_span()), Ok("+"));
            assert!(start > text[..start].chars().count());
        }
        assert!(unit.sequential_iterations().is_empty());
        let good = expression(sources, file, "2L");
        assert_eq!(
            unit.expression_type(UnitExpressionId::new(unit_id, good))
                .and_then(|ty| unit.types().get(ty)),
            Some(&UnitTypeKind::Builtin(BuiltinType::Long))
        );
        assert!(unit.clone().validate().is_err());
    });
}

#[test]
fn selected_source_order_and_forward_types_keep_basic_qualification() {
    let mut sources = SourceMap::new();
    // A SourceMap can hold files outside the selected compilation unit.
    let _unselected = sources
        .add_source("not-selected.ko", FROZEN[3].0)
        .expect("source");
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "consumer.ko",
        "package p\nfun before(): Int = inferred",
    );
    let (provider_source, provider) = parsed(
        &mut sources,
        "provider.ko",
        "package p\nval inferred = 1\nfun after(): Int = inferred",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/a-consumer.ko", consumer_source, &consumer),
        SourceUnitInput::new("root", "p/z-provider.ko", provider_source, &provider),
    ];
    let (environment, types) = standard_environments();
    let mut snapshots = Vec::new();
    for selected in [inputs, [inputs[1], inputs[0]]] {
        let index = index_compilation_unit(&sources, &selected).expect("index");
        let names = resolve_compilation_unit_names(&sources, &selected, &index, &environment)
            .expect("names")
            .validate()
            .expect("valid names");
        assert_eq!(names.names().index().source_units().len(), 2);
        let typed =
            check_compilation_unit_types(&sources, &selected, &names, &types).expect("raw types");
        // Guide v0.46: the provider's top-level runtime value is L0167; the forward boundary
        // below is still observable as a recovery fact.
        let codes = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, ["L0167"], "{:?}", typed.diagnostics());
        let source_unit = |source| {
            names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|unit| unit.source_id() == source)
                .expect("selected source")
                .id()
        };
        let before = UnitExpressionId::new(
            source_unit(consumer_source),
            expression(&sources, &consumer, "inferred"),
        );
        let after = UnitExpressionId::new(
            source_unit(provider_source),
            expression(&sources, &provider, "inferred"),
        );
        assert_eq!(
            typed
                .expression_type(before)
                .and_then(|ty| typed.types().get(ty)),
            Some(&UnitTypeKind::Deferred(DeferredReason::ForwardValueType))
        );
        assert_eq!(
            typed
                .expression_type(after)
                .and_then(|ty| typed.types().get(ty)),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        snapshots.push(typed.expression_types().clone());
        assert!(
            typed.validate().is_err(),
            "a top-level runtime value cannot qualify"
        );
    }
    assert_eq!(snapshots[0], snapshots[1]);
}

#[path = "final_type_admission/complete.rs"]
mod complete;

#[path = "final_type_admission/static_recovery.rs"]
mod static_recovery;

#[path = "final_type_admission/simple_assignment.rs"]
mod simple_assignment;

#[path = "final_type_admission/failed_overload_trials.rs"]
mod failed_overload_trials;

#[path = "final_type_admission/unit_statement_map_write.rs"]
mod unit_statement_map_write;

#[path = "final_type_admission/iteration_recovery.rs"]
mod iteration_recovery;

#[path = "final_type_admission/primitive_arity.rs"]
mod primitive_arity;

#[path = "final_type_admission/member_qualifier_scaling.rs"]
mod member_qualifier_scaling;

#[test]
fn unit_final_admission_requires_the_original_name_and_environment_snapshot() {
    use lang_frontend::type_checking::{
        FinalTypeAdmissionError, FinalTypeAdmissionInternalError, complete_compilation_unit_types,
    };

    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "main.ko", "fun entry(): Unit {}");
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let (environment, types) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let resolve = || {
        resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap()
    };
    let names = resolve();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    let mut changed = types.clone();
    let clone = typed.clone();
    assert!(typed.is_same_analysis(&clone));
    assert!(complete_compilation_unit_types(&sources, &inputs, &names, &changed, &clone).is_ok());

    changed.authorize_text_source(&sources, source).unwrap();
    assert!(matches!(
        complete_compilation_unit_types(&sources, &inputs, &names, &changed, &typed),
        Err(FinalTypeAdmissionError::Internal(
            FinalTypeAdmissionInternalError::MismatchedAnalysisIdentity
        ))
    ));
    let refreshed = check_compilation_unit_types(&sources, &inputs, &names, &changed).unwrap();
    assert!(
        complete_compilation_unit_types(&sources, &inputs, &names, &changed, &refreshed).is_ok()
    );

    let foreign_names = resolve();
    let foreign = check_compilation_unit_types(&sources, &inputs, &foreign_names, &types).unwrap();
    assert!(!typed.is_same_analysis(&foreign));
    assert!(
        complete_compilation_unit_types(&sources, &inputs, &foreign_names, &types, &foreign)
            .is_ok()
    );
    assert!(matches!(
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &foreign),
        Err(FinalTypeAdmissionError::Internal(
            FinalTypeAdmissionInternalError::MismatchedAnalysisIdentity
        ))
    ));
}
