//! SPEC-0026：封闭常量类型与后续求值契约。

use lang_frontend::{
    diagnostic::Diagnostic,
    name_resolution::{
        SourceUnitId, SourceUnitInput, SourceUnitKey, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{
        BuiltinType, CompilationUnitTypes, ExpressionCategory, UnitExpressionId, UnitTypeKind,
        check_compilation_unit_types, standard_environments,
    },
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

// MemoryDocument is the default consumer; contract tests also exercise rooted inputs.
fn checked(text: &str) -> (SourceMap, CompilationUnitTypes) {
    let (sources, _, _, typed) = analyzed(text);
    (sources, typed)
}

fn analyzed(text: &str) -> (SourceMap, ParsedFile, SourceUnitId, CompilationUnitTypes) {
    analyzed_entry(text, false)
}

fn analyzed_entry(
    text: &str,
    rooted: bool,
) -> (SourceMap, ParsedFile, SourceUnitId, CompilationUnitTypes) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("constants.ko", text).expect("source");
    let parsed = parser_test_assertions::parse_file_twice(&sources, source, "constants");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let inputs = [if rooted {
        SourceUnitInput::new("root", "constants.ko", source, &parsed)
    } else {
        SourceUnitInput::memory_document(source, &parsed)
    }];
    let index = index_compilation_unit(&sources, &inputs).expect("unit index");
    let [indexed] = index.source_units() else {
        panic!("one source")
    };
    assert_eq!(indexed.source_id(), source);
    match (rooted, indexed.key()) {
        (false, SourceUnitKey::MemoryDocument) => {}
        (true, SourceUnitKey::Rooted { root, logical_path }) => {
            assert_eq!(root.as_str(), "root");
            assert_eq!(logical_path.as_str(), "constants.ko");
        }
        _ => panic!("requested entry identity"),
    }
    let (names, types) = standard_environments();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let names = names.validate().expect("valid unit names");
    let source_unit = names.names().index().source_units()[0].id();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
    (sources, parsed, source_unit, typed)
}

fn checked_entries(text: &str) -> [(SourceMap, CompilationUnitTypes); 2] {
    [false, true].map(|rooted| {
        let (sources, _, _, typed) = analyzed_entry(text, rooted);
        (sources, typed)
    })
}

fn assert_name_rejection(text: &str, code: &str, token: Option<&str>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("constants.ko", text).expect("source");
    let parsed = parser_test_assertions::parse_file_twice(&sources, source, "constant names");
    assert!(parsed.diagnostics().is_empty());
    let (names, _) = standard_environments();
    for input in [
        SourceUnitInput::memory_document(source, &parsed),
        SourceUnitInput::new("root", "constants.ko", source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let actual =
            resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
        assert_eq!(codes(actual.diagnostics()), [code], "{text}");
        if let Some(token) = token {
            assert_eq!(
                sources.slice(actual.diagnostics()[0].primary_span()),
                Ok(token)
            );
        }
        assert!(
            actual.validate().is_err(),
            "a name failure must not qualify any Unit constants"
        );
    }
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(|d| d.code().to_string()).collect()
}

#[test]
fn constant_types_are_closed_without_restricting_ordinary_variables() {
    // No nominal/nullable/global owner may be introduced through a const declaration.
    for (prefix, ty, value) in [
        ("", "Any", "1"),
        ("", "Any?", "1"),
        ("", "Double?", "1.5"),
        ("", "Int?", "1"),
        ("class Node {}\n", "Node", "Node()"),
        ("value class Token(val sample: Int)\n", "Token", "Token(1)"),
        ("", "Array<Int>", "arrayOf(1)"),
        ("enum class Color { Red }\n", "Color", "Color.Red"),
        ("", "() -> Int", "{ 1 }"),
    ] {
        // Ordinary variables remain legal in a local scope, independent of the
        // separate Unit restriction on top-level runtime values.
        for (_, value) in checked_entries(&format!(
            "{prefix}fun use(): Unit {{ val sample: {ty} = {value} }}"
        )) {
            assert!(
                value.diagnostics().is_empty(),
                "{ty}: {:?}",
                value.diagnostics()
            );
        }
        for (sources, constant) in
            checked_entries(&format!("{prefix}const val sample: {ty} = {value}"))
        {
            assert_eq!(codes(constant.diagnostics()), ["L0155"], "{ty}");
            assert_eq!(
                sources.slice(constant.diagnostics()[0].primary_span()),
                Ok(ty)
            );
            assert!(constant.constants().is_none());
        }
    }
}

#[test]
fn scalar_constant_types_accept_explicit_and_inferred_literals() {
    for (ty, value) in [
        ("Boolean", "true"),
        ("Byte", "1"),
        ("Short", "1"),
        ("Int", "1"),
        ("Long", "1L"),
        ("UByte", "1u"),
        ("UShort", "1u"),
        ("UInt", "1u"),
        ("ULong", "1uL"),
        ("Char", "'文'"),
        ("String", "\"text\""),
        ("Double", "-1.5"),
    ] {
        for annotation in [format!(": {ty}"), String::new()] {
            let (_, typed) = checked(&format!("const val sample{annotation} = {value}"));
            assert!(
                typed.diagnostics().is_empty(),
                "{ty}{annotation}: {:?}",
                typed.diagnostics()
            );
        }
    }
}

#[test]
fn invalid_inferred_constant_type_points_to_initializer_without_type_error_cascade() {
    let (sources, typed) = checked("enum class Color { Red }\nconst val sample = Color.Red");
    assert_eq!(codes(typed.diagnostics()), ["L0155"]);
    assert_eq!(
        sources
            .slice(typed.diagnostics()[0].primary_span())
            .unwrap(),
        "Color.Red"
    );
    for ty in ["Int", "Double"] {
        let (_, typed) = checked(&format!("const val sample: {ty} = true"));
        assert_eq!(codes(typed.diagnostics()), ["L0084"]);
    }
}

#[test]
fn constant_type_gate_applies_inside_object_and_companion_namespaces() {
    for (source, code, token) in [
        (
            "object Config { const val sample: Any = 1 }",
            "L0155",
            "Any",
        ),
        (
            "class Config { companion { const val sample: Any? = 1 } }",
            "L0155",
            "Any?",
        ),
        (
            "object Config { const val sample: Double? = 1.5 }",
            "L0155",
            "Double?",
        ),
        (
            "class Config { companion { const val sample: Int? = 1 } }",
            "L0155",
            "Int?",
        ),
    ] {
        for (sources, typed) in checked_entries(source) {
            assert_eq!(codes(typed.diagnostics()), [code], "{source}");
            assert_eq!(
                sources.slice(typed.diagnostics()[0].primary_span()),
                Ok(token)
            );
            assert!(typed.constants().is_none());
        }
    }
}

#[test]
fn associated_constant_selection_uses_declaration_namespace_and_concrete_type() {
    for declaration in [
        "class Config { companion { const val LIMIT = BASE\nconst val BASE: Int = 7 } }",
        "value class Config(val item: Int) { companion { const val LIMIT = BASE\nconst val BASE: Int = 7 } }",
        "interface Config { companion { const val LIMIT = BASE\nconst val BASE: Int = 7 } }",
        "enum class Config { One; companion { const val LIMIT = BASE\nconst val BASE: Int = 7 } }",
        "object Config { const val LIMIT = BASE\nconst val BASE: Int = 7 }",
    ] {
        // Concrete Int facts must be available even if the use precedes the declaration.
        for source in [
            format!("{declaration}\nfun selected(): Int = Config.LIMIT"),
            format!("fun selected(): Int = Config.LIMIT\n{declaration}"),
        ] {
            for rooted in [false, true] {
                let (sources, parsed, unit, typed) = analyzed_entry(&source, rooted);
                assert!(
                    typed.diagnostics().is_empty(),
                    "{source}: {:?}",
                    typed.diagnostics()
                );
                let (expression, _) = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find(|(_, node)| sources.slice(node.span()) == Ok("Config.LIMIT"))
                    .expect("member expression");
                let expression = UnitExpressionId::new(unit, expression);
                let facts = typed
                    .constants()
                    .expect("all classifier kinds publish constants");
                let usage = facts
                    .uses()
                    .iter()
                    .find(|usage| usage.expression() == expression)
                    .expect("selected qualified runtime use");
                let limit = facts
                    .declarations()
                    .iter()
                    .find(|decl| sources.slice(decl.declaration_span()) == Ok("LIMIT"))
                    .expect("Config.LIMIT declaration");
                assert_eq!(usage.target(), limit.symbol());
                assert_eq!(usage.value(), limit.value());
                assert_eq!(
                    usage.value(),
                    &lang_frontend::type_checking::ConstValue::Integer {
                        ty: BuiltinType::Int,
                        value: 7
                    }
                );
                assert_eq!(facts.declarations().len(), 2);
                assert_eq!(facts.uses().len(), 2); // initializer dependency and qualified runtime use
                assert_eq!(
                    typed.expression_category(expression),
                    Some(ExpressionCategory::Temporary)
                );
                assert_eq!(typed.expression_type(expression), Some(usage.ty()));
                assert_eq!(
                    typed.types().get(usage.ty()),
                    Some(&UnitTypeKind::Builtin(BuiltinType::Int)),
                    "{source}"
                );
            }
        }
    }
}

#[test]
fn associated_constant_visibility_is_precise_in_both_unit_entries() {
    for declaration in [
        "class Config { companion { private const val LIMIT: Int = 7 } }",
        "object Config { private const val LIMIT: Int = 7 }",
    ] {
        let text = format!("{declaration}\nfun inspect(): Int = Config.LIMIT");
        for (sources, typed) in checked_entries(&text) {
            assert_eq!(codes(typed.diagnostics()), ["L0154"], "{declaration}");
            assert_eq!(
                sources.slice(typed.diagnostics()[0].primary_span()),
                Ok("LIMIT")
            );
        }
    }
    let text = "class Config { companion { private const val LIMIT: Int = 7\nconst val COPY: Int = Config.LIMIT } }";
    for (_, typed) in checked_entries(text) {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn missing_associated_constants_are_precise_at_unit_name_admission() {
    for (declaration, member) in [
        ("class Config {}", "MISSING"),
        (
            "interface Protocol { companion { const val LIMIT: Int = 7 } }\nclass Config : Protocol {}",
            "LIMIT",
        ),
    ] {
        assert_name_rejection(
            &format!("{declaration}\nfun use(): Unit {{ val selected = Config.{member} }}"),
            "L0080",
            Some(member),
        );
    }
}

#[test]
fn associated_constant_selection_does_not_override_a_value_receiver() {
    let source = "class Config { companion { const val LIMIT: Int = 7 } }\nclass Holder(val LIMIT: Boolean)\nfun inspect(Config: Holder): Boolean = Config.LIMIT";
    let (sources, parsed, source_unit, typed) = analyzed(source);
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let (expression, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| sources.slice(node.span()).unwrap() == "Config.LIMIT")
        .unwrap();
    let expression = UnitExpressionId::new(source_unit, expression);
    assert_eq!(
        typed
            .types()
            .get(typed.expression_type(expression).unwrap()),
        Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    );
    assert_eq!(
        typed.expression_category(expression),
        Some(ExpressionCategory::Place)
    );
}

#[test]
fn associated_constant_selection_does_not_create_an_inout_place() {
    let (_, typed) = checked(
        "object Config { const val LIMIT: Int = 7 }\nfun mutate(inout item: Int): Unit {}\nfun inspect(): Unit { mutate(&Config.LIMIT) }",
    );
    assert_eq!(codes(typed.diagnostics()), ["L0122"]);
}

#[test]
fn associated_constant_inout_is_rejected_after_overload_type_filtering() {
    let (_, typed) = checked(
        "object Config { const val LIMIT: Int = 7 }\nfun mutate(inout item: Int): Unit {}\nfun mutate(inout item: Boolean): Unit {}\nfun inspect(): Unit { mutate(&Config.LIMIT) }",
    );
    assert_eq!(codes(typed.diagnostics()), ["L0122"]);
}

#[test]
fn constant_expressions_reject_runtime_work_even_in_a_short_circuit_rhs() {
    for (prefix, expression, invalid, expected) in [
        (
            "fun compute(): Int = 7\n",
            "compute()",
            "compute()",
            &["L0156"][..],
        ),
        (
            "val ordinary: Int = 7\n",
            "ordinary + 1",
            "ordinary",
            &["L0167", "L0156"][..],
        ),
        (
            "fun probe(): Boolean = true\n",
            "false && probe()",
            "probe()",
            &["L0156"][..],
        ),
        (
            "",
            "if (true) { 1 } else { 2 }",
            "if (true) { 1 } else { 2 }",
            &["L0156"][..],
        ),
        ("", "\"answer ${1}\"", "\"answer ${1}\"", &["L0156"][..]),
        ("", "1.0 == 2.0", "1.0 == 2.0", &["L0156"][..]),
    ] {
        let text = format!("{prefix}const val sample = {expression}");
        for (sources, typed) in checked_entries(&text) {
            assert_eq!(codes(typed.diagnostics()), expected, "{expression}");
            assert_eq!(
                sources.slice(typed.diagnostics().last().unwrap().primary_span()),
                Ok(invalid)
            );
            assert!(typed.constants().is_none());
        }
    }
}

#[test]
fn constant_dependency_cycles_include_short_circuit_edges() {
    for source in [
        "const val first: Int = first",
        "const val first: Int = second\nconst val second: Int = first",
        "const val first = second\nconst val second = first",
        "const val first: Boolean = false && second\nconst val second: Boolean = first",
    ] {
        let (sources, typed) = checked(source);
        assert_eq!(codes(typed.diagnostics()), ["L0157"], "{source}");
        assert_eq!(
            sources
                .slice(typed.diagnostics()[0].primary_span())
                .unwrap(),
            "first"
        );
        let (_, repeated) = checked(source);
        // 独立 analysis owner 不相等；比较完整可观察诊断，而非 owner token。
        assert_eq!(
            format!("{:?}", typed.diagnostics()),
            format!("{:?}", repeated.diagnostics())
        );
    }
}

#[test]
fn constant_expression_type_errors_and_invalid_dependencies_do_not_cascade() {
    for (source, expected) in [
        ("const val sample: Int = true", &[("L0084", "true")][..]),
        (
            "fun compute(): Int = 1\nconst val first = bad == 1.0\nconst val bad = compute()",
            &[("L0156", "bad == 1.0"), ("L0156", "compute()")],
        ),
        (
            "fun compute(): Int = 1\nconst val first: Int = second + compute()\nconst val second: Int = first",
            &[("L0156", "compute()")],
        ),
        (
            "const val first: Int = first\nconst val second: Int = second",
            &[("L0157", "first"), ("L0157", "second")],
        ),
    ] {
        for (sources, typed) in checked_entries(source) {
            let actual = typed
                .diagnostics()
                .iter()
                .map(|d| {
                    (
                        d.code().to_string(),
                        sources.slice(d.primary_span()).unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                actual
                    .iter()
                    .map(|(code, token)| (code.as_str(), *token))
                    .collect::<Vec<_>>(),
                expected,
                "{source}"
            );
            assert!(typed.constants().is_none());
        }
    }
    // Eligibility checks both operands but must not eagerly evaluate a short-circuited division.
    for (_, typed) in checked_entries(
        "const val first: Boolean = false && (1 / 0 == 0)\nconst val second: Int = 1 + 2 * 3",
    ) {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate_constants().is_ok());
    }
}

#[test]
fn constant_qualification_rechecks_forward_operand_types() {
    for source in [
        "const val sample = flag == flag\nconst val flag = true",
        "const val flag = true\nconst val sample = flag == flag",
        "const val sample = (other) == (other)\nconst val other = flag\nconst val flag = true",
    ] {
        let (_, typed) = checked(source);
        assert_eq!(codes(typed.diagnostics()), ["L0156"], "{source}");
    }
    for source in [
        "const val sample = flag == true\nconst val flag = 1",
        "const val flag = 1\nconst val sample = flag == true",
        "const val sample = flag == 1.0\nconst val flag = 1",
        "const val flag = 1\nconst val sample = flag == 1.0",
    ] {
        let (_, typed) = checked(source);
        assert_eq!(codes(typed.diagnostics()), ["L0085"], "{source}");
    }
}

#[test]
fn constant_qualification_rejects_companion_this_before_type_cascades() {
    for declaration in [
        "const val sample = this",
        "const val sample: Int = this",
        "const val sample = this.field",
        "const val sample = field",
        "const val sample: T = 1",
        "const val sample = 1 is T",
        "const val sample = T.member",
        "const val sample = this.member()",
        "const val sample = member()",
    ] {
        assert_name_rejection(
            &format!(
                "class Config<T>(val field: Int) {{ fun member(): Int = field\ncompanion {{ {declaration} }} }}"
            ),
            "L0153",
            None,
        );
    }
}

#[test]
fn constant_evaluation_reports_checked_arithmetic_failures() {
    for expression in [
        "2147483647 + 1",
        "(-2147483648) - 1",
        "100000 * 100000",
        "1 / 0",
        "1 % 0",
        "(-2147483648) / -1",
        "(-2147483648) % -1",
        "18446744073709551615uL + 1uL",
        "0u - 1u",
        "-(-2147483648)",
    ] {
        for (_, typed) in checked_entries(&format!("const val sample = {expression}")) {
            assert_eq!(codes(typed.diagnostics()), ["L0158"], "{expression}");
        }
    }
}

#[test]
fn constant_evaluation_keeps_short_circuit_and_invalid_dependency_boundaries() {
    for source in [
        "const val sample = false && (1 / 0 == 0)",
        "const val sample = true || (2147483647 + 1 == 0)",
        "const val sample = (answer == 42) || (1 / 0 == 0)\nconst val answer = 6 * 7",
        "const val sample = (\"a\" + \"b\" == \"ab\") || (1 / 0 == 0)",
    ] {
        for (_, typed) in checked_entries(source) {
            assert!(
                typed.diagnostics().is_empty(),
                "{source}: {:?}",
                typed.diagnostics()
            );
        }
    }
    for (_, typed) in checked_entries("const val bad = 1 / 0\nconst val dependent = bad + 1") {
        assert_eq!(codes(typed.diagnostics()), ["L0158"]);
    }
}

#[test]
fn constant_evaluation_uses_associated_declared_integer_widths_and_operator_spans() {
    for (ty, max, one) in [
        ("Byte", "127", "1"),
        ("Short", "32767", "1"),
        ("Long", "9223372036854775807L", "1L"),
        ("UByte", "255u", "1u"),
        ("UShort", "65535u", "1u"),
    ] {
        for (sources, typed) in checked_entries(&format!(
            "const val sample = Limits.MAX + Limits.ONE\nobject Limits {{ const val MAX: {ty} = {max}\nconst val ONE: {ty} = {one} }}"
        )) {
            assert_eq!(codes(typed.diagnostics()), ["L0158"], "{ty}");
            assert_eq!(
                sources
                    .slice(typed.diagnostics()[0].primary_span())
                    .unwrap(),
                "+"
            );
        }
    }
}

#[test]
fn forward_constants_are_typed_before_runtime_consumers() {
    let (sources, parsed, source_unit, typed) =
        analyzed("fun answer(): Int = FIRST + 1\nconst val FIRST = SECOND\nconst val SECOND = 41");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let (expression, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| sources.slice(node.span()).unwrap() == "FIRST + 1")
        .unwrap();
    let expression = UnitExpressionId::new(source_unit, expression);
    assert_eq!(
        typed
            .types()
            .get(typed.expression_type(expression).unwrap()),
        Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    );
    let (_, typed) = checked("fun answer(): Int = FLAG + 1\nconst val FLAG = true");
    assert_eq!(codes(typed.diagnostics()), ["L0085"]);
}

#[test]
fn constant_facts_publish_exact_values_dependencies_and_runtime_reads() {
    use lang_frontend::type_checking::ConstValue;
    let source = "fun answer(): Int = Config.answer\nobject Config { const val answer = seed + 1\nconst val seed = 41 }\nconst val flag = true\nconst val byte: Byte = -128\nconst val short: Short = -32768\nconst val long: Long = -9223372036854775808L\nconst val ubyte: UByte = 255u\nconst val ushort: UShort = 65535u\nconst val uint = 4294967295u\nconst val ulong = 18446744073709551615uL\nconst val character = '中'\nconst val text = \"中\\n\" + \"文\"";
    for rooted in [false, true] {
        let (sources, parsed, unit, typed) = analyzed_entry(source, rooted);
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let qualified = typed
            .clone()
            .validate_constants()
            .expect("constant capability");
        assert!(qualified.types().is_same_analysis(&typed));
        assert!(std::ptr::eq(
            qualified.constants(),
            qualified.types().constants().expect("same product facts")
        ));
        let (_, _, _, fresh) = analyzed_entry(source, rooted);
        assert!(
            !qualified.types().is_same_analysis(&fresh),
            "new source analysis may not share identity"
        );
        let facts = qualified.constants();
        assert_eq!(facts.declarations().len(), 12);
        for declaration in facts.declarations() {
            let name = sources.slice(declaration.declaration_span()).unwrap();
            let expected = match name {
                "answer" => ConstValue::Integer {
                    ty: BuiltinType::Int,
                    value: 42,
                },
                "seed" => ConstValue::Integer {
                    ty: BuiltinType::Int,
                    value: 41,
                },
                "flag" => ConstValue::Boolean(true),
                "byte" => ConstValue::Integer {
                    ty: BuiltinType::Byte,
                    value: -128,
                },
                "short" => ConstValue::Integer {
                    ty: BuiltinType::Short,
                    value: -32768,
                },
                "long" => ConstValue::Integer {
                    ty: BuiltinType::Long,
                    value: -9223372036854775808,
                },
                "ubyte" => ConstValue::Integer {
                    ty: BuiltinType::UByte,
                    value: 255,
                },
                "ushort" => ConstValue::Integer {
                    ty: BuiltinType::UShort,
                    value: 65535,
                },
                "uint" => ConstValue::Integer {
                    ty: BuiltinType::UInt,
                    value: 4294967295,
                },
                "ulong" => ConstValue::Integer {
                    ty: BuiltinType::ULong,
                    value: 18446744073709551615,
                },
                "character" => ConstValue::Char('中'),
                "text" => ConstValue::String(std::sync::Arc::from("中\n文".as_bytes())),
                _ => panic!("unexpected constant {name}"),
            };
            assert_eq!(declaration.value(), &expected, "{name}");
            assert_eq!(
                typed.symbol_type(declaration.symbol()),
                Some(declaration.ty())
            );
            assert_eq!(declaration.symbol().source_unit(), unit);
            let expected_dependencies = if name == "answer" {
                &["seed"][..]
            } else {
                &[][..]
            };
            assert_eq!(
                declaration
                    .dependencies()
                    .iter()
                    .map(|symbol| {
                        let dependency = facts
                            .declarations()
                            .iter()
                            .find(|candidate| candidate.symbol() == *symbol)
                            .expect("exact dependency in same Unit");
                        sources
                            .slice(dependency.declaration_span())
                            .expect("original declaration")
                    })
                    .collect::<Vec<_>>(),
                expected_dependencies
            );
        }
        let mut reads = facts
            .uses()
            .iter()
            .map(|usage| {
                let declaration = facts
                    .declarations()
                    .iter()
                    .find(|declaration| declaration.symbol() == usage.target())
                    .expect("original targeted declaration");
                assert_eq!(usage.expression().source_unit(), unit);
                assert_eq!(usage.value(), declaration.value());
                assert_eq!(typed.expression_type(usage.expression()), Some(usage.ty()));
                assert_eq!(
                    typed.expression_category(usage.expression()),
                    Some(ExpressionCategory::Temporary)
                );
                let node = parsed
                    .ast()
                    .expressions()
                    .get(usage.expression().expression())
                    .expect("original operand");
                (
                    sources.slice(node.span()).unwrap(),
                    sources.slice(declaration.declaration_span()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        reads.sort_unstable();
        assert_eq!(reads, [("Config.answer", "answer"), ("seed", "seed")]);
    }
}

#[test]
fn invalid_constant_analysis_does_not_publish_partial_facts() {
    for source in [
        "const val good = 1\nconst val bad = 1 / 0",
        "const val good = 1\nconst val bad: Int = true",
        "const val good = 1\nconst val bad = bad",
        "const val good = 1\nval runtime: Int = true",
    ] {
        let (_, typed) = checked(source);
        assert!(typed.constants().is_none(), "{source}");
    }
    assert_name_rejection(
        "const val good = 1\nval runtime = unknown",
        "L0080",
        Some("unknown"),
    );
}

#[test]
fn constant_acceptance_infers_exact_reference_types_and_values() {
    use lang_frontend::type_checking::ConstValue;
    for (ty, literal, expected) in [
        (BuiltinType::Boolean, "false", ConstValue::Boolean(false)),
        (
            BuiltinType::Byte,
            "-128",
            ConstValue::Integer {
                ty: BuiltinType::Byte,
                value: -128,
            },
        ),
        (
            BuiltinType::Short,
            "-32768",
            ConstValue::Integer {
                ty: BuiltinType::Short,
                value: -32768,
            },
        ),
        (
            BuiltinType::Int,
            "2147483647",
            ConstValue::Integer {
                ty: BuiltinType::Int,
                value: 2147483647,
            },
        ),
        (
            BuiltinType::Long,
            "9223372036854775807L",
            ConstValue::Integer {
                ty: BuiltinType::Long,
                value: 9223372036854775807,
            },
        ),
        (
            BuiltinType::UByte,
            "255u",
            ConstValue::Integer {
                ty: BuiltinType::UByte,
                value: 255,
            },
        ),
        (
            BuiltinType::UShort,
            "65535u",
            ConstValue::Integer {
                ty: BuiltinType::UShort,
                value: 65535,
            },
        ),
        (
            BuiltinType::UInt,
            "4294967295u",
            ConstValue::Integer {
                ty: BuiltinType::UInt,
                value: 4294967295,
            },
        ),
        (
            BuiltinType::ULong,
            "18446744073709551615uL",
            ConstValue::Integer {
                ty: BuiltinType::ULong,
                value: 18446744073709551615,
            },
        ),
        (BuiltinType::Char, "'\\n'", ConstValue::Char('\n')),
        // Guide 05 §36.2（v0.58）：Float/Double 常量按 IEEE 754 位模式保存，前缀负号翻转符号位。
        (
            BuiltinType::Double,
            "3.141592653589793",
            ConstValue::Double(std::f64::consts::PI.to_bits()),
        ),
        (
            BuiltinType::Double,
            "-0.0",
            ConstValue::Double((-0.0f64).to_bits()),
        ),
        (
            BuiltinType::Float,
            "-2.5f",
            ConstValue::Float((-2.5f32).to_bits()),
        ),
        (
            BuiltinType::String,
            "\"中\\n文\"",
            ConstValue::String(std::sync::Arc::from("中\n文".as_bytes())),
        ),
    ] {
        let source = format!(
            "const val sample = seed\nconst val seed: {} = {literal}",
            ty.name()
        );
        let (sources, typed) = checked(&source);
        let facts = typed
            .constants()
            .unwrap_or_else(|| panic!("{source}: {:?}", typed.diagnostics()));
        for declaration in facts.declarations() {
            assert_eq!(declaration.value(), &expected);
            assert_eq!(
                typed.types().get(declaration.ty()),
                Some(&UnitTypeKind::Builtin(ty))
            );
            if sources.slice(declaration.declaration_span()).unwrap() == "sample" {
                assert_eq!(declaration.dependencies().len(), 1);
            }
        }
        let (_, repeated) = checked(&source);
        let observable = |typed: &CompilationUnitTypes| {
            typed
                .constants()
                .unwrap()
                .declarations()
                .iter()
                .map(|declaration| {
                    (
                        declaration.symbol(),
                        declaration.value().clone(),
                        declaration.dependencies().to_vec(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(observable(&typed), observable(&repeated));
    }
}

#[test]
fn constant_acceptance_evaluates_the_closed_operator_set() {
    use lang_frontend::type_checking::ConstValue;
    for (expression, expected) in [
        ("!false", true),
        ("true && false", false),
        ("false || true", true),
        ("1 < 2", true),
        ("1 <= 1", true),
        ("2 > 3", false),
        ("2 >= 2", true),
        ("1 == 1", true),
        ("1 != 1", false),
        ("\"a\" + \"b\" == \"ab\"", true),
        ("\"a\" != \"b\"", true),
    ] {
        let (_, typed) = checked(&format!("const val sample = {expression}"));
        assert_eq!(
            typed.constants().unwrap().declarations()[0].value(),
            &ConstValue::Boolean(expected),
            "{expression}"
        );
    }
    for (expression, expected) in [
        ("+7", 7),
        ("-7", -7),
        ("6 + 2", 8),
        ("6 - 2", 4),
        ("6 * 2", 12),
        ("7 / 2", 3),
        ("-7 % 2", -1),
    ] {
        let (_, typed) = checked(&format!("const val sample = {expression}"));
        assert_eq!(
            typed.constants().unwrap().declarations()[0].value(),
            &ConstValue::Integer {
                ty: BuiltinType::Int,
                value: expected
            },
            "{expression}"
        );
    }
}

#[test]
fn constant_acceptance_long_graphs_publish_values_or_complete_ordered_cycle_labels() {
    use lang_frontend::{diagnostic::DiagnosticDetail, type_checking::ConstValue};
    for cyclic in [false, true] {
        let mut source = (0..127)
            .map(|index| format!("const val c{index}: Int = c{}\n", index + 1))
            .collect::<String>();
        source.push_str(if cyclic {
            "const val c127: Int = c0"
        } else {
            "const val c127: Int = 7"
        });
        let (sources, typed) = checked(&source);
        if cyclic {
            assert_eq!(codes(typed.diagnostics()), ["L0157"]);
            let diagnostic = &typed.diagnostics()[0];
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "c0");
            let labels = diagnostic
                .details()
                .iter()
                .filter_map(|detail| match detail {
                    DiagnosticDetail::Label(label) => {
                        Some(sources.slice(label.span()).unwrap().to_owned())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                labels,
                (1..128)
                    .map(|index| format!("c{index}"))
                    .collect::<Vec<_>>()
            );
        } else {
            let facts = typed.constants().unwrap();
            assert_eq!(facts.declarations().len(), 128);
            assert!(
                facts
                    .declarations()
                    .iter()
                    .all(|declaration| declaration.value()
                        == &ConstValue::Integer {
                            ty: BuiltinType::Int,
                            value: 7
                        })
            );
        }
    }
}

#[test]
fn constant_acceptance_overload_trials_commit_only_final_constant_reads() {
    let (_, typed) = checked(
        "object Limits { const val LIMIT = 7 }\nfun resolve(callback: (Int) -> Int): Int = 1\nfun resolve(callback: (String) -> String): String = \"text\"\nfun intResult(input: Int): Int = input\nfun use(): Unit { val selected = resolve { intResult(it) + Limits.LIMIT } }",
    );
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert_eq!(typed.constants().unwrap().uses().len(), 1);
    assert_eq!(typed.calls().len(), 2);
    for (body, code) in [("Limits.LIMIT", "L0124"), ("Limits.TEXT", "L0123")] {
        let (_, typed) = checked(&format!(
            "object Limits {{ const val LIMIT = 7\nconst val TEXT = \"text\" }}\nfun resolve(callback: (Int) -> Int): Int = 1\nfun resolve(callback: (String) -> Int): Int = 2\nfun use(): Unit {{ val selected = resolve {{ {body} }} }}"
        ));
        assert_eq!(codes(typed.diagnostics()), [code]);
        assert!(typed.constants().is_none());
        assert!(typed.calls().is_empty());
    }
}
