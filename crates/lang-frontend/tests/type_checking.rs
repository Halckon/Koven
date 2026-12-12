//! SPEC-0019 基础类型、局部推导和返回契约集成测试。

use lang_frontend::{
    diagnostic::{Diagnostic, DiagnosticDetail},
    name_resolution::{
        NameEnvironment, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{
        BuiltinType, Capability, CompilationUnitTypeError, DeferredReason, IntrinsicCallable,
        IntrinsicTypeConstructor, TypeCheckingError, TypeEnvironment, UnitExpressionId,
        check_compilation_unit_types,
    },
};
use std::{fs, path::Path};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "type_checking/control_join_regressions.rs"]
mod control_join_regressions;

#[path = "type_checking/resource_unit.rs"]
mod resource_unit;

#[path = "type_checking/non_null_unit.rs"]
mod non_null_unit;

#[path = "type_checking/nominal_arity_spans.rs"]
mod nominal_arity_spans;

#[path = "type_checking/destructuring_termination.rs"]
mod destructuring_termination;
#[path = "type_checking/safe_member.rs"]
mod safe_member;

#[path = "type_checking/enum_type_position.rs"]
mod enum_type_position;

#[path = "type_checking/unit_entries.rs"]
mod unit_entries;

#[path = "type_checking/scalar_unit.rs"]
mod scalar_unit;

#[path = "type_checking/rc_unit.rs"]
mod rc_unit;

#[path = "type_checking/interface_unit.rs"]
mod interface_unit;

#[path = "type_checking/raw_followup.rs"]
mod raw_followup;

#[path = "type_checking/nullable_when_unit.rs"]
mod nullable_when_unit;

#[path = "type_checking/nominal_unit.rs"]
mod nominal_unit;

use parser_test_assertions::parse_file_twice;

const BUILTINS: [BuiltinType; 16] = [
    BuiltinType::Byte,
    BuiltinType::Short,
    BuiltinType::Int,
    BuiltinType::Long,
    BuiltinType::UByte,
    BuiltinType::UShort,
    BuiltinType::UInt,
    BuiltinType::ULong,
    BuiltinType::Float,
    BuiltinType::Double,
    BuiltinType::Boolean,
    BuiltinType::Char,
    BuiltinType::String,
    BuiltinType::Unit,
    BuiltinType::Nothing,
    BuiltinType::Any,
];

fn parse(text: &str) -> (SourceMap, ParsedFile) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("types.ko", text).expect("source");
    let parsed = parse_file_twice(&sources, source, "type checking source");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (sources, parsed)
}

fn environments() -> (NameEnvironment, TypeEnvironment) {
    let mut names = NameEnvironment::new();
    let mut declarations = Vec::new();
    for builtin in BUILTINS {
        declarations.push((
            names.declare_type(builtin.name()).expect("builtin"),
            builtin,
        ));
    }
    let capabilities = [
        (
            names.declare_type("Copyable").expect("Copyable"),
            Capability::Copyable,
        ),
        (
            names.declare_type("Transferable").expect("Transferable"),
            Capability::Transferable,
        ),
    ];
    let containers = [
        (
            names.declare_type("Box").expect("Box"),
            IntrinsicTypeConstructor::Box,
        ),
        (
            names.declare_type("Rc").expect("Rc"),
            IntrinsicTypeConstructor::Rc,
        ),
        (
            names.declare_type("Array").expect("Array"),
            IntrinsicTypeConstructor::Array,
        ),
        (
            names.declare_type("List").expect("List"),
            IntrinsicTypeConstructor::List,
        ),
        (
            names.declare_type("MutableList").expect("MutableList"),
            IntrinsicTypeConstructor::MutableList,
        ),
    ];
    let constructors = [
        (
            names.declare_function("arrayOf").expect("arrayOf"),
            IntrinsicCallable::ArrayOf,
        ),
        (
            names.declare_function("listOf").expect("listOf"),
            IntrinsicCallable::ListOf,
        ),
        (
            names
                .declare_function("mutableListOf")
                .expect("mutableListOf"),
            IntrinsicCallable::MutableListOf,
        ),
        (
            names.declare_function("replace").expect("replace"),
            IntrinsicCallable::Replace,
        ),
        (
            names.declare_function("swap").expect("swap"),
            IntrinsicCallable::Swap,
        ),
    ];
    let mut types = TypeEnvironment::new(&names);
    for (symbol, builtin) in declarations {
        types.bind_builtin(symbol, builtin).expect("binding");
    }
    for (symbol, capability) in capabilities {
        types
            .bind_capability(symbol, capability)
            .expect("capability binding");
    }
    for (symbol, container) in containers {
        types
            .bind_intrinsic(symbol, container)
            .expect("container binding");
    }
    for (symbol, constructor) in constructors {
        types
            .bind_intrinsic_callable(symbol, constructor)
            .expect("constructor binding");
    }
    (names, types)
}

fn source_inputs(file: &ParsedFile) -> [SourceUnitInput<'_>; 2] {
    [
        SourceUnitInput::memory_document(file.source_id(), file),
        SourceUnitInput::new("root", "types.ko", file.source_id(), file),
    ]
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

fn diagnostic_spans<'a>(sources: &'a SourceMap, diagnostic: &Diagnostic) -> (&'a str, &'a str) {
    let primary = sources
        .slice(diagnostic.primary_span())
        .expect("primary text");
    let label = diagnostic
        .details()
        .iter()
        .find_map(|detail| match detail {
            DiagnosticDetail::Label(label) => sources.slice(label.span()).ok(),
            DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
        })
        .expect("diagnostic label");
    (primary, label)
}

#[test]
fn jump_targets_stop_at_callable_boundaries() {
    let (_, _, entries) = unit_entries::checked_entries(
        "fun valid(flag: Boolean): Unit {\n\
         while (flag) { if (flag) { continue } else { break } }\n\
         loop {\n\
         val callback: () -> Unit = { loop { break } }\n\
         break\n\
         }\n\
         }",
    );
    for (_, valid) in entries {
        assert!(valid.diagnostics().is_empty(), "{:?}", valid.diagnostics());
    }

    let (sources, _, entries) = unit_entries::checked_entries(
        "val top = break\n\
         fun invalid(): Unit {\n\
         continue\n\
         loop {\n\
         val callback: () -> Unit = { break }\n\
         break\n\
         }\n\
         }",
    );
    for (_, invalid) in entries {
        let (top_level, jumps) = invalid
            .diagnostics()
            .split_first()
            .expect("top-level rejection");
        assert_eq!(top_level.code().to_string(), "L0167");
        assert_eq!(sources.slice(top_level.primary_span()).unwrap(), "val");
        assert_eq!(codes(jumps), ["L0142", "L0142", "L0142"]);
        assert_eq!(
            jumps
                .iter()
                .map(|diagnostic| diagnostic.message())
                .collect::<Vec<_>>(),
            [
                "break is not inside an enclosing loop in this callable",
                "continue is not inside an enclosing loop in this callable",
                "break is not inside an enclosing loop in this callable",
            ]
        );
        let primary_text = jumps
            .iter()
            .map(|diagnostic| {
                sources
                    .slice(diagnostic.primary_span())
                    .expect("diagnostic primary span")
            })
            .collect::<Vec<_>>();
        assert_eq!(primary_text, ["break", "continue", "break"]);
    }
}

#[test]
fn bottom_non_null_and_numeric_boundaries_do_not_widen_silently() {
    let (sources, _, entries) = unit_entries::checked_entries(
        "val outside = return\n\
         fun boundaries(): Unit {\n\
             val min: Byte = -128\n\
             val max: Byte = 127\n\
             val unsigned: UByte = 255u\n\
             val optional: Int? = 1\n\
             val required = optional!!\n\
             val invalidAssert = 1!!\n\
             val negativeUnsigned = -1u\n\
             val overflow: Byte = 128\n\
             val noSignedToUnsigned: UInt = 1\n\
         }",
    );
    for (_, typed) in entries {
        assert_eq!(
            codes(typed.diagnostics()),
            ["L0167", "L0086", "L0085", "L0085", "L0090", "L0084"]
        );
        assert_eq!(
            sources.slice(typed.diagnostics()[0].primary_span()),
            Ok("val")
        );
    }
}

#[test]
fn repeated_checks_are_deterministic_and_foreign_source_maps_fail() {
    let (sources, parsed) = parse(
        "enum class Choice { First, Second }
         fun select(input: Choice): Int = when (input) {
             is Choice.First -> 1
             is Choice.Second -> 2
         }",
    );
    let (environment, types) = environments();
    for input in source_inputs(&parsed) {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("names")
            .validate()
            .expect("validated names");
        let unit = index.source_units()[0].id();
        let first = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("first");
        let second =
            check_compilation_unit_types(&sources, &inputs, &names, &types).expect("second");
        assert!(first.diagnostics().is_empty(), "{:?}", first.diagnostics());
        assert_eq!(first.types(), second.types());
        assert_eq!(first.diagnostics(), second.diagnostics());
        assert_ne!(first.expression_types().len(), 0);
        for (id, _) in parsed.ast().expressions().iter() {
            let id = UnitExpressionId::new(unit, id);
            assert_eq!(first.expression_type(id), second.expression_type(id));
        }
        assert!(!first.is_same_analysis(&second));
        assert!(matches!(
            check_compilation_unit_types(&SourceMap::new(), &inputs, &names, &types),
            Err(CompilationUnitTypeError::MismatchedInputs)
        ));
    }
}

#[test]
fn long_enum_domains_and_deep_smart_cast_conditions_stay_deterministic() {
    let mut text = String::from("enum class Large { ");
    for index in 0..128 {
        if index != 0 {
            text.push_str(", ");
        }
        text.push_str(&format!("C{index}"));
    }
    text.push_str(" }\nfun select(input: Large): Int = when (input) {\n");
    for index in 0..128 {
        text.push_str(&format!("Large.C{index} -> {index}\n"));
    }
    text.push_str("}\n");
    text.push_str("enum class Shape { Circle(radius: Int), Point }\n");
    text.push_str("fun deep(shape: Shape): Boolean = shape is Shape.Circle");
    for _ in 0..96 {
        text.push_str(" && shape.radius > 0");
    }
    text.push('\n');

    let (sources, _, [(_, memory), (_, rooted)]) = unit_entries::checked_entries(&text);
    let cases = |typed: &lang_frontend::type_checking::CompilationUnitTypes| {
        typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|declaration| declaration.nominal())
            .flat_map(|nominal| nominal.enum_cases())
            .map(|case| {
                (
                    sources.slice(case.name_span()).unwrap(),
                    case.payloads().len(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert!(
        memory.diagnostics().is_empty(),
        "{:?}",
        memory.diagnostics()
    );
    assert_eq!(memory.diagnostics(), rooted.diagnostics());
    assert_eq!(cases(&memory), cases(&rooted));
    assert_eq!(cases(&memory).len(), 130);
}

#[test]
fn environment_identity_is_explicit_and_duplicate_or_wrong_bindings_fail_loud() {
    let (sources, parsed) = parse("fun datum(): Int = 1");
    let (names, types) = environments();
    let (_, foreign_types) = environments();
    for input in source_inputs(&parsed) {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let resolution = resolve_compilation_unit_names(&sources, &inputs, &index, &names)
            .expect("names")
            .validate()
            .expect("validated names");
        assert!(check_compilation_unit_types(&sources, &inputs, &resolution, &types).is_ok());
        assert!(matches!(
            check_compilation_unit_types(&sources, &inputs, &resolution, &foreign_types),
            Err(CompilationUnitTypeError::MismatchedNameEnvironment)
        ));
    }

    let mut duplicate = types.clone();
    let int = names
        .symbols()
        .iter()
        .find(|symbol| symbol.name() == "Int")
        .expect("Int")
        .id();
    assert!(matches!(
        duplicate.bind_builtin(int, BuiltinType::Int),
        Err(TypeCheckingError::InvalidExternalBinding)
    ));
    let copyable = names
        .symbols()
        .iter()
        .find(|symbol| symbol.name() == "Copyable")
        .expect("Copyable")
        .id();
    assert!(matches!(
        duplicate.bind_capability(copyable, Capability::Copyable),
        Err(TypeCheckingError::InvalidExternalBinding)
    ));
}

#[test]
fn numeric_overflow_is_a_source_diagnostic_not_an_internal_failure() {
    let operand = "340282366920938463463374607431768211456";
    let (sources, _, entries) =
        unit_entries::checked_entries(&format!("fun check(): Unit {{ val huge = {operand} }}"));
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0090"]);
        assert_eq!(
            sources.slice(typed.diagnostics()[0].primary_span()),
            Ok(operand)
        );
    }
}

#[test]
fn interface_delegation_validates_targets_types_and_conflicts() {
    let valid = "interface Draw { fun draw(): Unit }\n\
                 class Renderer : Draw { override fun draw(): Unit {} }\n\
                 class Screen(val renderer: Renderer) : Draw by renderer {}\n\
                 class Generic<T: Draw>(val target: T) : Draw by target {}";
    let (_, _, entries) = unit_entries::checked_entries(valid);
    for (_, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.signatures().delegations().len(), 2);
    }

    let invalid = "interface Draw { fun draw(): Unit }\n\
                   class Renderer : Draw { override fun draw(): Unit {} }\n\
                   class Other {}\n\
                   const val outside: Int = 0\n\
                   class Mutable(var renderer: Renderer) : Draw by renderer {}\n\
                   class WrongScope(val actual: Renderer) : Draw by outside {}\n\
                   class Wrong(val other: Other) : Draw by other {}";
    let (sources, _, entries) = unit_entries::checked_entries(invalid);
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0103", "L0103", "L0104"]);
        let targets = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| sources.slice(diagnostic.primary_span()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(targets, ["renderer", "outside", "other"]);
    }

    let conflicts = "interface Draw { fun act(): Unit }\n\
                     interface Reset { fun act(): Unit }\n\
                     interface Default { fun act(): Unit {} }\n\
                     class Drawer : Draw { override fun act(): Unit {} }\n\
                     class Resetter : Reset { override fun act(): Unit {} }\n\
                     class Two(val draw: Drawer, val reset: Resetter) : Draw by draw, Reset by reset {}\n\
                     class Mixed(val draw: Drawer) : Draw by draw, Default {}\n\
                     class Resolved(val draw: Drawer, val reset: Resetter) : Draw by draw, Reset by reset { override fun act(): Unit {} }";
    let (_, _, entries) = unit_entries::checked_entries(conflicts);
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0105", "L0105"]);
    }
}

#[test]
fn unit_postfix_nodes_keep_distinct_raw_deferrals() {
    use lang_frontend::type_checking::{UnitTypeKind, UnitTypeRefId};

    // `deferred` 是重载集合，引用按 Guide 07 保持 OverloadSelection 延迟。
    let text = "fun deferred(input: Int): Int = input
        fun deferred(input: Long): Long = input
        class Sample {
            fun inspect(): Unit {
                val top: Any = this
                val indexed = this[0]
                val casted = this as Int
                val propagated = this?
                val callable = ::deferred
                val (left, right) = this
                val leftValue = left
                val rightValue = right
            }
        }";
    let (sources, file, entries) = unit_entries::checked_entries(text);
    for (source, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        for (spelling, reason) in [
            ("this[0]", DeferredReason::Index),
            ("this as Int", DeferredReason::CastOrTypeTest),
            ("this?", DeferredReason::ErrorPropagation),
            ("::deferred", DeferredReason::OverloadSelection),
            ("left", DeferredReason::Destructuring),
            ("right", DeferredReason::Destructuring),
        ] {
            let matching = file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, expr)| sources.slice(expr.span()) == Ok(spelling))
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            let [id] = matching.as_slice() else {
                panic!("expected one raw expression for {spelling}: {matching:?}");
            };
            assert_eq!(
                typed
                    .expression_type(UnitExpressionId::new(source, *id))
                    .and_then(|ty| typed.types().get(ty)),
                Some(&UnitTypeKind::Deferred(reason)),
                "{spelling}",
            );
        }
        let [any] = file
            .ast()
            .type_refs()
            .iter()
            .filter(|(_, ty)| sources.slice(ty.span()) == Ok("Any"))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
            .try_into()
            .expect("one Any annotation");
        assert_eq!(
            typed
                .type_ref_type(UnitTypeRefId::new(source, any))
                .and_then(|ty| typed.types().get(ty)),
            Some(&UnitTypeKind::Deferred(
                DeferredReason::AnyValueRepresentation
            )),
        );
    }
}

#[test]
fn checked_in_phase2_type_fixtures_execute_real_pass_and_fail_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2");
    for (directory, should_pass) in [("type-pass", true), ("type-fail", false)] {
        let mut files = fs::read_dir(root.join(directory))
            .expect("fixture directory")
            .map(|entry| entry.expect("fixture entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "ko"))
            .collect::<Vec<_>>();
        files.sort();
        assert_eq!(
            files.len(),
            if should_pass { 10 } else { 11 },
            "zero or unexpected {directory} fixtures"
        );
        for path in files {
            let text = fs::read_to_string(&path).expect("UTF-8 fixture");
            let (sources, file, entries) = unit_entries::checked_entries(&text);
            let expected = (!should_pass).then(|| {
                fs::read_to_string(path.with_extension("diag")).expect("diagnostic sidecar")
            });
            for (entry, (_, typed)) in ["MemoryDocument", "Rooted"].into_iter().zip(entries) {
                let diagnostics = typed.diagnostics();
                if let Some(expected) = &expected {
                    let actual = diagnostics
                        .iter()
                        .map(|diagnostic| {
                            let span = diagnostic.primary_span();
                            assert_eq!(span.source_id(), file.source_id(), "{entry} {path:?}");
                            assert!(sources.slice(span).is_ok(), "{entry} {path:?}");
                            format!("{}\t{}\t{}", diagnostic.code(), span.start(), span.end())
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n";
                    assert_eq!(&actual, expected, "{entry} {path:?}");
                } else {
                    assert!(diagnostics.is_empty(), "{entry} {path:?}: {diagnostics:?}");
                }
            }
        }
    }
}

#[test]
fn nullable_when_subject_categories_preserve_source_and_stability() {
    use lang_frontend::type_checking::NullableWhenSubjectCategory as Category;
    for (source, category) in [
        (
            "fun read(own x: Node?): Int = when (x) { null -> 0; else -> 1 }",
            Category::OwnedRoot,
        ),
        (
            "fun read(x: Node?): Int = when (x) { null -> 0; else -> 1 }",
            Category::BorrowRoot,
        ),
        (
            "fun read(inout x: Node?): Int = when (x) { null -> 0; else -> 1 }",
            Category::InoutRoot,
        ),
        (
            "fun read(h: Holder): Int = when (h.item) { null -> 0; else -> 1 }",
            Category::OrdinaryField,
        ),
        (
            "fun read(xs: Array<Node?>): Int = when (xs[0]) { null -> 0; else -> 1 }",
            Category::ContainerElement,
        ),
        (
            "fun make(): Node? = null\nfun read(): Int = when (make()) { null -> 0; else -> 1 }",
            Category::Temporary,
        ),
        (
            "fun read(own x: Box<Token>?): Int = when (x) { null -> 0; else -> 1 }",
            Category::OwnedRoot,
        ),
        (
            "fun read(own x: Rc<Int>?): Int = when (x) { null -> 0; else -> 1 }",
            Category::OwnedRoot,
        ),
        (
            "fun read(own x: Int?): Int = when (x) { null -> 0; else -> 1 }",
            Category::OwnedRoot,
        ),
    ] {
        let text = format!(
            "class Node {{}}\nvalue class Token(val item: Int)\nclass Holder(val item: Node?)\n{source}"
        );
        // Backend eligibility lives in the ordinary Unit native and lowering
        // tests; source classification does not itself authorize an emission.
        let (sources, file, entries) = unit_entries::checked_entries(&text);
        for (unit, typed) in entries {
            assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
            let [plan] = typed.nullable_whens() else {
                panic!("expected one nullable when: {source}");
            };
            assert_eq!(plan.expression().source_unit(), unit);
            assert_eq!(plan.subject().source_unit(), unit);
            assert_eq!(plan.source_category(), category, "{source}");
            let subject = file
                .ast()
                .expressions()
                .get(plan.subject().expression())
                .unwrap();
            let span = sources.slice(subject.span()).unwrap();
            assert_eq!(
                span,
                source
                    .split_once("= when (")
                    .unwrap()
                    .1
                    .rsplit_once(") {")
                    .unwrap()
                    .0
            );
            let named = matches!(
                category,
                Category::OwnedRoot | Category::BorrowRoot | Category::InoutRoot
            );
            assert_eq!(
                plan.stable_symbol().map(|id| id.source_unit()),
                named.then_some(unit),
                "{source}"
            );
        }
    }
}

#[test]
fn nullable_when_domains_encode_null_match_and_non_null_fallthrough() {
    use lang_frontend::type_checking::{UnitNullableWhenDomain as Domain, UnitTypeKind};
    let (sources, parsed, entries) = unit_entries::checked_entries(
        "fun extract(x: Int?): Int = when (x) { null -> 0; else -> x }",
    );
    for (source, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let [plan] = typed.nullable_whens() else {
            panic!("one nullable when");
        };
        assert_eq!(plan.expression().source_unit(), source);
        let [null, otherwise] = plan.entries() else {
            panic!("null and else entries");
        };
        assert_eq!(null.input_domain(), Domain::Nullable);
        let [alternative] = null.alternatives() else {
            panic!("one null alternative");
        };
        assert_eq!(alternative.matched_domain(), Domain::Null);
        assert_eq!(alternative.remaining_domain(), Domain::NonNull);
        assert_eq!(null.remaining_domain(), Domain::NonNull);
        assert_eq!(otherwise.input_domain(), Domain::NonNull);
        assert_eq!(otherwise.body_domain(), Domain::NonNull);
        assert_eq!(otherwise.remaining_domain(), Domain::Empty);
        let [use_] = typed.nullable_when_uses() else {
            panic!("only the else branch reads the extracted payload");
        };
        assert_eq!(use_.control(), plan.expression());
        assert_eq!(use_.body(), otherwise.body());
        assert_eq!(use_.entry_index(), 1);
        assert_eq!(
            typed
                .expression_type(use_.expression())
                .and_then(|ty| typed.types().get(ty)),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        let read = parsed
            .ast()
            .expressions()
            .get(use_.expression().expression())
            .unwrap();
        assert_eq!(sources.slice(read.span()), Ok("x"));
    }
}

#[test]
fn nullable_when_successful_overload_trial_publishes_only_selected_plan() {
    use lang_frontend::type_checking::UnitTypeKind;

    let text = "fun choose(callback: (Int?) -> Int): Int = 1
        fun choose(callback: (Boolean?) -> Boolean): Boolean = true
        fun use(): Unit { val selected = choose { when (it) { null -> 0; else -> it } } }";
    let (_, _, entries) = unit_entries::checked_entries(text);
    for (source, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let [plan] = typed.nullable_whens() else {
            panic!("only the selected overload publishes a nullable when plan");
        };
        assert_eq!(plan.expression().source_unit(), source);
        assert_eq!(
            typed.types().get(plan.inner_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        let [use_] = typed.nullable_when_uses() else {
            panic!("only the selected overload publishes a payload use");
        };
        assert_eq!(use_.control(), plan.expression());
        assert_eq!(use_.entry_index(), 1);
        assert_eq!(
            typed.expression_type(use_.expression()),
            Some(plan.inner_type())
        );
    }
}

#[test]
fn calling_deinit_as_unqualified_name_is_rejected_as_unresolved() {
    let text = "class Resource {\n\
                    deinit() {}\n\
                    fun test(): Unit {\n\
                        deinit()\n\
                    }\n\
                }";
    let (sources, parsed) = parse(text);
    let (names, _) = environments();
    for input in source_inputs(&parsed) {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let resolution =
            resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
        assert_eq!(codes(resolution.diagnostics()), ["L0080"]);
        assert_eq!(
            sources.slice(resolution.diagnostics()[0].primary_span()),
            Ok("deinit")
        );
        assert!(
            resolution.validate().is_err(),
            "unknown callable cannot qualify Unit names"
        );
    }
}

#[test]
fn grouped_null_when_selector_keeps_nullable_context_and_finite_coverage() {
    use lang_frontend::{
        parser::{Expression, WhenCondition},
        type_checking::{UnitExpressionId, UnitTypeKind},
    };
    let text = "fun select(x: Boolean?): Int = when (x) { ((null)), true -> if (x == null) 0 else 1; false -> if (x) 3 else 2 }";
    let (_, parsed, entries) = unit_entries::checked_entries(text);
    for (source, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let (control, WhenCondition::Expression(selector)) = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                let Expression::When { entries, .. } = node.payload() else {
                    return None;
                };
                Some((id, &entries[0].conditions[0]))
            })
            .expect("one When and its first selector")
        else {
            panic!("ordinary selector");
        };
        let control = UnitExpressionId::new(source, control);
        assert_eq!(typed.when_closed_after(control), Some(2));
        assert_eq!(typed.when_final_selector_count(control, 1), Some(1));
        // Null and true reach the first body, so the read before its
        // explicit null test must still carry the original nullable type.
        let read_offset = text.find("x == null").unwrap();
        let read = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (node.span().start() == read_offset && matches!(node.payload(), Expression::Name))
                    .then_some(UnitExpressionId::new(source, id))
            })
            .expect("read of x in the mixed arm");
        let ty = typed.expression_type(read).unwrap();
        assert!(matches!(
            typed.types().get(ty),
            Some(UnitTypeKind::Nullable(_))
        ));
        assert!(typed.non_null_use(read).is_none());
        let mut expression = *selector;
        for depth in 0..=2 {
            let ty = typed
                .expression_type(UnitExpressionId::new(source, expression))
                .unwrap();
            assert!(
                matches!(typed.types().get(ty), Some(UnitTypeKind::Nullable(inner))
                if typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean)))
            );
            let node = parsed.ast().expressions().get(expression).unwrap();
            if depth == 2 {
                assert!(matches!(
                    node.payload(),
                    Expression::Literal(lang_frontend::parser::LiteralKind::Null)
                ));
            } else {
                let Expression::Group { expression: inner } = node.payload() else {
                    panic!("nested group");
                };
                expression = *inner;
            }
        }
    }
}

#[test]
fn grouped_null_when_selector_still_rejects_missing_nullable_context() {
    for text in [
        "fun select(x: Boolean): Int = when (x) { ((null)), true -> 1; else -> 0 }",
        "fun select(): Int = when { ((null)), true -> 1; else -> 0 }",
    ] {
        let (sources, _, entries) = unit_entries::checked_entries(text);
        for (_, typed) in entries {
            let [diagnostic] = typed.diagnostics() else {
                panic!("expected one diagnostic: {:?}", typed.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0083");
            assert_eq!(sources.slice(diagnostic.primary_span()), Ok("null"));
        }
    }
}
