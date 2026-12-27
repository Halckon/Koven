//! SPEC-0287 Map/MutableMap 类型系统、Hashable 约束与借用操作测试。

use lang_frontend::{
    name_resolution::{
        NameResolution, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

use parser_test_assertions::parse_file_twice;

#[path = "type_map/consume.rs"]
mod consume;

#[path = "type_map/generic_enum_keys.rs"]
mod generic_enum_keys;

#[path = "type_map/generic_value_keys.rs"]
mod generic_value_keys;

#[path = "type_map/value_enum_keys.rs"]
mod value_enum_keys;

fn parsed(text: &str) -> (SourceMap, ParsedFile) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("map_test.ko", text).expect("source");
    let parsed = parse_file_twice(&sources, source, "map type source");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (sources, parsed)
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    MemoryDocument,
    Rooted,
}

const ENTRIES: [Entry; 2] = [Entry::MemoryDocument, Entry::Rooted];

impl Entry {
    fn input<'a>(self, file: &'a ParsedFile, path: &'a str) -> SourceUnitInput<'a> {
        match self {
            Self::MemoryDocument => SourceUnitInput::memory_document(file.source_id(), file),
            Self::Rooted => SourceUnitInput::new("root", path, file.source_id(), file),
        }
    }

    fn assert_identity(
        self,
        index: &lang_frontend::name_resolution::CompilationUnitIndex,
        file: &ParsedFile,
        path: &str,
    ) {
        use lang_frontend::name_resolution::SourceUnitKey;
        let [source] = index.source_units() else {
            panic!("one original source")
        };
        assert_eq!(source.source_id(), file.source_id());
        assert!(match (self, source.key()) {
            (Self::MemoryDocument, SourceUnitKey::MemoryDocument) => true,
            (Self::Rooted, SourceUnitKey::Rooted { root, logical_path }) =>
                root.as_str() == "root" && logical_path.as_str() == path,
            _ => false,
        });
    }
}

fn checked_entries(
    text: &str,
) -> (
    SourceMap,
    [lang_frontend::type_checking::CompilationUnitTypes; 2],
) {
    let (sources, file) = parsed(text);
    let (environment, types) = standard_environments();
    let results = ENTRIES.map(|entry| {
        let inputs = [entry.input(&file, "map_test.ko")];
        let index = index_compilation_unit(&sources, &inputs).expect("unit index");
        entry.assert_identity(&index, &file, "map_test.ko");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("unit names");
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().expect("valid names");
        check_compilation_unit_types(&sources, &inputs, &names, &types).expect("unit types")
    });
    (sources, results)
}

fn checked_unit(text: &str) -> lang_frontend::type_checking::CompilationUnitTypes {
    checked_unit_with_sources(text).1
}

fn checked_unit_with_sources(
    text: &str,
) -> (
    SourceMap,
    lang_frontend::type_checking::CompilationUnitTypes,
) {
    let (sources, file) = parsed(text);
    let (environment, types) = standard_environments();
    let source = file.source_id();
    let inputs = [SourceUnitInput::new("root", "map_test.ko", source, &file)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    (sources, typed)
}

#[test]
fn unit_map_signatures_check_hashable_and_storable_arguments() {
    for constructor in ["Map", "MutableMap"] {
        let typed = checked_unit(&format!(
            "fun bad(m: {constructor}<List<Int>, String>): Unit {{}}"
        ));
        assert!(
            typed
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0161"),
            "{:?}",
            typed.diagnostics()
        );
        let typed = checked_unit(&format!("fun bad(m: {constructor}<Int, Any>): Unit {{}}"));
        assert!(
            !typed.diagnostics().is_empty(),
            "Any must not enter Map storage in a signature"
        );
    }
}

#[test]
fn structural_map_keys_share_signature_and_body_admission() {
    let source = r#"
        fun <K : Hashable> accepts(key: K): Unit {}
        fun table(key: Composite): Map<Composite, Int> {
            accepts(key)
            return mapOf<Composite, Int>()
        }
        value class MetricKey(val region: String, val tier: Int)
        fun counters(): Unit {
            var counts: MutableMap<MetricKey, Int> = mutableMapOf()
            val key = MetricKey("us", 1)
            accepts(key)
            counts[key] = 3
            val found: Int? = counts[MetricKey("us", 1)]
        }
        value class Composite(val leaf: Leaf, val rank: UInt)
        value class Leaf(val live: Boolean, val code: Char, val epoch: Long)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn structural_map_keys_require_each_nested_field_to_be_hashable() {
    for leaf in [
        "value class Leaf(val number: Float)",
        "value class Leaf(val number: Double)",
        "class Leaf(val number: Int) { fun hashCode(): Int = 0 }",
    ] {
        let source = format!(
            "{leaf}\n\
             value class Composite(val leaf: Leaf)\n\
             fun bad(table: Map<Composite, Int>): Unit {{}}\n\
             fun badConstruction(): Unit {{ val table = mutableMapOf<Composite, Int>() }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let diagnostics = typed.diagnostics();
            assert_eq!(diagnostics.len(), 2, "{leaf}: {diagnostics:?}");
            for diagnostic in diagnostics {
                assert_eq!(diagnostic.code().to_string(), "L0161");
                assert_eq!(
                    sources.slice(diagnostic.primary_span()).unwrap(),
                    "Composite"
                );
            }
        }
    }
}

#[test]
fn copyable_enum_map_keys_share_signature_body_and_bound_admission() {
    let source = r#"
        fun <K : Hashable> accepts(key: K): Unit {}
        fun collection(key: Key): Map<Key, Int> {
            accepts(key)
            return mapOf<Key, Int>()
        }
        enum class Part { Number(number: Long), Empty }
        enum class Key { Code(part: Part, enabled: Boolean), Empty }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn move_only_enum_map_keys_share_signature_body_and_bound_admission() {
    let source = r#"
        fun <K : Hashable> accepts(key: K): Unit {}
        fun collection(key: Key): Map<Key, Int> {
            accepts(key)
            return mapOf<Key, Int>()
        }
        enum class Part { Text(text: String), Empty }
        enum class Key { Code(part: Part, enabled: Boolean), Empty }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn string_enum_map_keys_use_existing_hashable_value_class_payloads() {
    let positive = r#"
        value class Part(val number: Long, val flag: Boolean)
        value class OwnedPart(val text: String)
        enum class Key { First(part: Part), Text(marker: String), Empty }
        enum class OwnedKey { First(part: OwnedPart), Empty }
        fun <K : Hashable> accepts(key: K): Unit {}
        fun collection(key: Key): Map<Key, Int> {
            accepts(key)
            return mapOf<Key, Int>()
        }
        fun ownedCollection(key: OwnedKey): Map<OwnedKey, Int> {
            accepts(key)
            return mapOf<OwnedKey, Int>()
        }
    "#;
    for typed in checked_entries(positive).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let negative = r#"
        value class Part(val number: Float)
        enum class Key { First(part: Part, marker: String), Empty }
        fun invalid(table: Map<Key, Int>): Unit {}
        fun invalidConstruction(): Unit { val table = mutableMapOf<Key, Int>() }
    "#;
    let (sources, entries) = checked_entries(negative);
    for typed in entries {
        assert_eq!(typed.diagnostics().len(), 2, "{:?}", typed.diagnostics());
        for diagnostic in typed.diagnostics() {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "Key");
        }
    }
}

#[test]
fn copyable_enum_map_keys_accept_hashable_value_class_leaves() {
    let source = r#"
        value class Part(val range: LongRange, val live: Boolean, val letter: Char)
        enum class Key { First(part: Part), Empty }
        fun <K : Hashable> accepts(key: K): Unit {}
        fun collection(key: Key): Map<Key, Int> {
            accepts(key)
            return mapOf<Key, Int>()
        }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn copyable_enum_map_keys_require_hashable_leaf_fields_in_value_class_payloads() {
    for declaration in [
        "value class Part(val number: Float)",
        "value class Part(val number: Double?)",
        "value class Inner(val x: Int)\nvalue class Part(val owned: Box<Inner>)",
        "value class Inner(val number: Float)\nvalue class Part(val inner: Inner)",
        "enum class Inner { Number(number: Double), Empty }\nvalue class Part(val inner: Inner)",
    ] {
        let source = format!(
            "{declaration}\n\
             enum class Key {{ First(part: Part), Empty }}\n\
             fun invalid(table: Map<Key, Int>): Unit {{}}\n\
             fun invalidConstruction(): Unit {{ val table = mutableMapOf<Key, Int>() }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            assert_eq!(
                typed.diagnostics().len(),
                2,
                "{source}: {:?}",
                typed.diagnostics()
            );
            for diagnostic in typed.diagnostics() {
                assert_eq!(diagnostic.code().to_string(), "L0161");
                assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "Key");
            }
        }
    }
}

#[test]
fn enum_map_keys_reject_unsupported_payloads() {
    for (declarations, key) in [
        (
            "enum class Part { Number(number: Long), Invalid(number: Float) }\n\
             enum class Key { Code(part: Part), Empty }",
            "Key",
        ),
        (
            "enum class Part { Text(text: String), Invalid(number: Double) }\n\
             enum class Key { Code(part: Part), Empty }",
            "Key",
        ),
    ] {
        let source = format!(
            "{declarations}\n\
             fun bad(table: Map<{key}, Int>): Unit {{}}\n\
             fun badConstruction(): Unit {{ val table = mutableMapOf<{key}, Int>() }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let diagnostics = typed.diagnostics();
            assert_eq!(diagnostics.len(), 2, "{source}: {diagnostics:?}");
            for diagnostic in diagnostics {
                assert_eq!(diagnostic.code().to_string(), "L0161");
                assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), key);
            }
        }
    }
}

#[test]
fn map_nullable_value_queries_require_scoped_access_with_diagnostic_span() {
    for (query, code) in [("m.get(1)", "L0130"), ("m[1]", "L0130")] {
        let text = format!("fun read(m: Map<Int, Int?>): Unit {{ val result = {query} }}");
        let (sources, entries) = checked_entries(&text);
        for unit in &entries {
            let diagnostics = unit.diagnostics();
            let diagnostic = diagnostics
                .iter()
                .find(|d| d.code().to_string() == code)
                .unwrap_or_else(|| panic!("{text}: {diagnostics:?}"));
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), query);
            assert!(diagnostic.message().contains("withValue"));
        }
        assert!(entries.iter().all(|unit| unit.map_gets().is_empty()));
    }
}

#[test]
fn map_move_only_get_contract_stays_rejected_including_nullable_values() {
    for value in ["String", "String?"] {
        for query in ["m.get(1)", "m[1]"] {
            let text = format!("fun read(m: Map<Int, {value}>): Unit {{ val result = {query} }}");
            let (sources, entries) = checked_entries(&text);
            for unit in &entries {
                let diagnostics = unit.diagnostics();
                let diagnostic = diagnostics
                    .iter()
                    .find(|d| d.code().to_string() == "L0136")
                    .unwrap_or_else(|| panic!("{text}: {diagnostics:?}"));
                assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), query);
            }
        }
    }
}

#[test]
fn test_map_and_mutable_map_construction_and_members() {
    let text = r#"
        fun test() {
            val m: Map<Int, Int> = mapOf<Int, Int>()
            val mm: MutableMap<String, Int> = mutableMapOf<String, Int>()
            val size: Int = m.size
            val contains: Boolean = m.contains(1)
            val v: Int? = m.get(1)
            val vi: Int? = m[1]
            mm.put("key", 42)
            val rem: Int? = mm.remove("key")
            mm["key2"] = 100
        }
    "#;
    for typed in checked_entries(text).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn test_map_key_must_be_hashable() {
    let text = r#"
        fun bad_key(m: Map<List<Int>, String>) {}
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0161");
    }
}

#[test]
fn test_mutable_map_key_must_be_hashable() {
    let text = r#"
        fun bad_key(m: MutableMap<List<Int>, String>) {}
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0161");
    }
}

#[test]
fn test_map_type_argument_arity_check() {
    let text = r#"
        fun bad_arity_1(m: Map<Int>) {}
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0091");
    }
}

#[test]
fn test_map_readonly_mutation_disallowed() {
    let text = r#"
        fun bad_mut(m: Map<Int, String>) {
            m[1] = "val"
            m.put(1, "val")
            m.remove(1)
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 3, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0129");
        assert_eq!(diagnostics[1].code().to_string(), "L0130");
        assert_eq!(diagnostics[2].code().to_string(), "L0130");
    }
}

#[test]
fn test_map_method_must_be_called() {
    let text = r#"
        fun bad_member(m: Map<Int, String>) {
            val f = m.get
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0130");
    }
}

#[test]
fn test_map_key_and_value_type_mismatches() {
    let text = r#"
        fun test_mismatch(m: Map<Int, Int>, mm: MutableMap<Int, Int>) {
            val v1 = m.get("not_int")
            val v2 = m["not_int"]
            mm.put("not_int", 42)
            mm.put(1, "not_int")
            mm["not_int"] = 42
            mm[1] = "not_int"
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 6, "{:?}", diagnostics);
        for d in diagnostics {
            assert_eq!(d.code().to_string(), "L0084");
        }
    }
}

#[test]
fn test_move_only_value_index_read_disallowed() {
    let text = r#"
        class NonCopyable(val x: Int)

        fun test(m: Map<Int, NonCopyable>) {
            val item = m[1]
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0136");
    }
}

#[test]
fn test_move_only_value_get_disallowed() {
    let text = r#"
        class NonCopyable(val x: Int)

        fun test(m: Map<Int, NonCopyable>) {
            val item = m.get(1)
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0136");
    }
}

#[test]
fn test_string_value_map_get_is_move_only() {
    let text = r#"
        fun test(m: Map<Int, String>) {
            val s = m.get(1)
        }
    "#;
    for typed in checked_entries(text).1 {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{:?}", diagnostics);
        assert_eq!(diagnostics[0].code().to_string(), "L0136");
    }
}

#[test]
fn test_map_multifile_compilation_unit() {
    let mut sources = SourceMap::new();
    let file1 = sources
        .add_source(
            "file1.ko",
            r#"
                fun create_map(): Map<String, Int> = mapOf<String, Int>()
            "#,
        )
        .expect("source1");
    let file2 = sources
        .add_source(
            "file2.ko",
            r#"
                fun read_size(): Int {
                    val m = create_map()
                    return m.size
                }
            "#,
        )
        .expect("source2");
    let parsed1 = parse_file_twice(&sources, file1, "unit file 1");
    let parsed2 = parse_file_twice(&sources, file2, "unit file 2");
    assert!(parsed1.diagnostics().is_empty());
    assert!(parsed2.diagnostics().is_empty());

    let (names, types) = standard_environments();
    let inputs = [
        SourceUnitInput::new("unit", "file1.ko", file1, &parsed1),
        SourceUnitInput::new("unit", "file2.ko", file2, &parsed2),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let unit_names = resolve_compilation_unit_names(&sources, &inputs, &index, &names)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &unit_names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let _validated = typed.validate().unwrap();
}

#[test]
fn map_nullable_borrow_argument_requires_a_non_null_proof() {
    for query in ["values.get(1)", "values.remove(1)"] {
        let text = format!(
            "fun observe(value: Int): Unit {{}}\nfun entry(): Unit {{\n var values = mutableMapOf<Int, Int>()\n val result = {query}\n observe(result)\n}}"
        );
        let (sources, entries) = checked_entries(&text);
        for unit in &entries {
            let diagnostics = unit.diagnostics();
            let error = diagnostics
                .iter()
                .find(|diagnostic| diagnostic.code().to_string() == "L0084")
                .unwrap_or_else(|| panic!("{query}: {diagnostics:?}"));
            assert_eq!(sources.slice(error.primary_span()).unwrap(), "result");
        }
        assert!(entries.iter().all(|unit| unit.non_null_uses().is_empty()));
    }
}

#[test]
fn single_map_queries_publish_only_with_a_checked_key() {
    use lang_frontend::type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind};
    let declarations = "fun reject(inout target: Int, input: Int): Int = input\nfun outer(inout target: Int?, value: Int?): Boolean { target = null; return true }";
    for (key, rejected, resolved) in [
        ("1", false, true),
        ("produce<Int>()", false, false),
        ("reject(&y, produce<Int>())", true, false),
    ] {
        for query in [format!("table[{key}]"), format!("table.get({key})")] {
            let outer = format!("outer(&x, ({query}))");
            let text = format!(
                "{declarations}\nfun run(produce: () -> Int, table: Map<Int, Int>): Unit {{ var x: Int? = 7; var y: Int? = 7; if (x != null) {{ {outer}; val after: Int = /*read*/x }} }}"
            );
            let (sources, file) = parsed(&text);
            let (environment, types) = standard_environments();
            for entry in ENTRIES {
                let inputs = [entry.input(&file, "map_test.ko")];
                let index = index_compilation_unit(&sources, &inputs).expect("unit index");
                entry.assert_identity(&index, &file, "map_test.ko");
                let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                    .expect("unit names");
                assert!(
                    names.diagnostics().is_empty(),
                    "{text}: {:?}",
                    names.diagnostics()
                );
                let names = names.validate().expect("valid unit names");
                let source_unit = names.names().index().source_units()[0].id();
                let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                    .expect("unit raw types");
                let expression = |expected| {
                    UnitExpressionId::new(
                        source_unit,
                        file.ast()
                            .expressions()
                            .iter()
                            .find(|(_, node)| sources.slice(node.span()) == Ok(expected))
                            .unwrap_or_else(|| panic!("expression not found: {expected}"))
                            .0,
                    )
                };
                let query_id = expression(&query);
                assert_eq!(typed.map_get(query_id).is_some(), resolved, "{text}");
                assert_eq!(typed.call(expression(&outer)).is_some(), resolved, "{text}");
                let actual = typed.types().get(typed.expression_type(query_id).unwrap());
                if rejected {
                    assert_eq!(actual, Some(&UnitTypeKind::Error), "{text}");
                } else {
                    assert!(
                        matches!(actual, Some(UnitTypeKind::Nullable(inner))
                    if typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))),
                        "{text}"
                    );
                }
                let [diagnostic] = typed.diagnostics() else {
                    panic!("expected one mismatch: {text}: {:?}", typed.diagnostics());
                };
                assert_eq!(diagnostic.code().to_string(), "L0084");
                let offset = if rejected {
                    text.find("reject(&y").unwrap() + "reject(&".len()
                } else {
                    text.find("/*read*/").unwrap() + "/*read*/".len()
                };
                assert_eq!(diagnostic.primary_span().start(), offset, "{text}");
            }
        }
    }
}

#[test]
fn single_nullable_wrappers_keep_map_recovery_separate_from_checked_facts() {
    use lang_frontend::type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind};

    let declarations = "fun take(a: Int, b: Int): Int = a\nfun reject(inout target: Int, input: Int): Int = input\nfun write(inout target: Int?): Int { target = null; return 0 }\nfun outer(inout target: Int?, value: Int): Boolean { target = null; return true }";
    for (value, selected, assertions, diagnostic_spans) in [
        ("table[1]!!", true, 1, vec![("L0084", "/*after*/x")]),
        ("table[1] ?: 0", true, 0, vec![("L0084", "/*after*/x")]),
        (
            "(table[produce<Int>()])!!",
            false,
            0,
            vec![("L0084", "/*after*/x")],
        ),
        (
            "table[produce<Int>()] ?: 0",
            false,
            0,
            vec![("L0084", "/*after*/x")],
        ),
        (
            "table[1] ?: table.get(produce<Int>())!!",
            false,
            0,
            vec![("L0084", "/*after*/x")],
        ),
        (
            "table[reject(&y, produce<Int>())]!!",
            false,
            0,
            vec![("L0084", "reject(&y")],
        ),
        (
            "table[reject(&y, produce<Int>())] ?: 0",
            false,
            0,
            vec![("L0084", "reject(&y")],
        ),
        (
            "table[produce<Int>()] ?: false",
            false,
            0,
            vec![("L0084", "false")],
        ),
        (
            "(table[produce<Int>()]!!)/*invalid*/!!",
            false,
            0,
            vec![("L0085", "/*invalid*/!!")],
        ),
        (
            "table[produce<Int>()] ?: write(&y)",
            false,
            0,
            vec![("L0084", "/*after*/x"), ("L0084", "/*written*/y")],
        ),
        (
            "table[produce<Int>()] ?: take(write(&y), return 0)",
            false,
            0,
            vec![("L0084", "/*after*/x")],
        ),
    ] {
        let outer = format!("outer(&x, ({value}))");
        let text = format!(
            "{declarations}\nfun run(produce: () -> Int, table: Map<Int, Int>): Int {{ var x: Int? = 7; var y: Int? = 7; if (x != null && y != null) {{ {outer}; val after: Int = /*after*/x; val written: Int = /*written*/y }}; return 0 }}"
        );
        let (sources, file) = parsed(&text);
        let (environment, types) = standard_environments();
        for entry in ENTRIES {
            let inputs = [entry.input(&file, "map_test.ko")];
            let index = index_compilation_unit(&sources, &inputs).expect("unit index");
            entry.assert_identity(&index, &file, "map_test.ko");
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .expect("unit names");
            assert!(
                names.diagnostics().is_empty(),
                "{text}: {:?}",
                names.diagnostics()
            );
            let names = names.validate().expect("valid unit names");
            let source_unit = names.names().index().source_units()[0].id();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .expect("unit raw types");
            let expression = |expected| {
                UnitExpressionId::new(
                    source_unit,
                    file.ast()
                        .expressions()
                        .iter()
                        .find(|(_, node)| sources.slice(node.span()) == Ok(expected))
                        .unwrap_or_else(|| panic!("expression not found: {expected}"))
                        .0,
                )
            };
            assert_eq!(
                typed.call(expression(&outer)).is_some(),
                selected,
                "{value}"
            );
            assert_eq!(typed.non_null_assertions().len(), assertions, "{value}");
            if assertions == 1 {
                assert!(
                    typed.non_null_assertion(expression(value)).is_some(),
                    "{value}"
                );
            }
            if diagnostic_spans[0].1 == "/*after*/x" {
                let value_ty = typed.expression_type(expression(value)).unwrap();
                assert_eq!(
                    typed.types().get(value_ty),
                    Some(&UnitTypeKind::Builtin(BuiltinType::Int)),
                    "{value}"
                );
            }
            let actual = typed
                .diagnostics()
                .iter()
                .map(|diagnostic| {
                    (
                        diagnostic.code().to_string(),
                        diagnostic.primary_span().start(),
                    )
                })
                .collect::<Vec<_>>();
            let expected = diagnostic_spans
                .iter()
                .map(|&(code, marker)| {
                    let operand = marker
                        .rsplit_once("*/")
                        .map_or(marker, |(_, operand)| operand);
                    let operand = operand.strip_prefix("reject(&").unwrap_or(operand);
                    (
                        code.to_owned(),
                        text.find(marker).unwrap() + marker.len() - operand.len(),
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "{value}");
        }
    }
}

#[test]
fn map_size_is_not_an_assignment_place() {
    for container in ["Map", "MutableMap"] {
        let text = format!("fun run(m: {container}<String, Int>): Unit {{ (m.size) = 2 }}");
        let (sources, entries) = checked_entries(&text);
        for typed in entries {
            let [diagnostic] = typed.diagnostics() else {
                panic!("one read-only size diagnostic: {:?}", typed.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0129");
            assert_eq!(sources.slice(diagnostic.primary_span()), Ok("="));
        }
    }
}

#[test]
fn map_factory_recovery_propagates_completion_and_isolates_dead_breaks() {
    let diverging = "fun badMapArgs(): Int {
                         val m = mapOf<Int, Int>(return 1)
                     }
                     fun deadBreakMapArgs(): Int {
                         loop { val m = mutableMapOf<Int, Int>(return 2, break) }
                     }";
    let (_, entries) = checked_entries(diverging);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0121", "L0121"]);
    }

    let completing = "fun badMapArgsCompleting(): Int {
                          val m = mapOf<Int, Int>(1)
                      }
                      fun reachableBreakMapArgs(): Int {
                          loop { val m = mutableMapOf<Int, Int>(1, break) }
                      }";
    let (_, entries) = checked_entries(completing);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0121", "L0088", "L0121", "L0088"]);
    }
}

#[test]
fn map_method_recovery_isolates_dead_operands_and_propagates_completion() {
    let diverging = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                     fun makeRo(x: Int): Map<Int, Int> = mapOf<Int, Int>()
                     fun deadGetArity(): Int {
                         loop { val v = makeMap(return 1).get(break, 2) }
                     }
                     fun deadReadOnlyPut(): Int {
                         loop { makeRo(return 2).put(break, 1) }
                     }
                     fun deadTypeArgs(): Int {
                         loop { val v = makeMap(return 3).get<Int>(break) }
                     }
                     fun deadRequireArity(): Int {
                         loop { val v = makeMap(return 4).requireValue(break, 1) }
                     }
                     fun deadWithArity(): Int {
                         loop { val ok = makeMap(return 5).withValue(break) }
                     }
                     fun divergingGetArityArg(m: Map<Int, Int>): Int {
                         val v = m.get(return 6, 2)
                     }";
    let (_, entries) = checked_entries(diverging);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert!(
            !codes.iter().any(|c| c == "L0088"),
            "diverging map method recovery must not cascade L0088: {codes:?}"
        );
        assert_eq!(
            codes,
            ["L0121", "L0130", "L0091", "L0121", "L0121", "L0121"]
        );
    }

    let completing = "fun reachableGetArityBreak(m: Map<Int, Int>): Int {
                          loop { val v = m.get(1, break) }
                      }
                      fun completingGetArity(m: Map<Int, Int>): Int {
                          val v = m.get(1, 2)
                      }
                      fun reachableReadOnlyPutBreak(m: Map<Int, Int>): Int {
                          loop { m.put(1, break) }
                      }";
    let (_, entries) = checked_entries(completing);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0121", "L0088", "L0121", "L0088", "L0130", "L0088"]
        );
    }
}

#[test]
fn map_consume_and_mutable_list_recovery_isolate_dead_operands_and_propagate_completion() {
    let diverging = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                     fun makeRo(x: Int): Map<Int, Int> = mapOf<Int, Int>()
                     fun makeList(x: Int): MutableList<Int> = mutableListOf<Int>()
                     fun makeRoList(x: Int): List<Int> = listOf<Int>()
                     fun deadConsumeRo(): Int {
                         loop { val m = makeRo(return 1).consume(break) }
                     }
                     fun deadConsumeArity(): Int {
                         loop { val m = makeMap(return 2).consume(break) }
                     }
                     fun deadAddRo(): Int {
                         loop { makeRoList(return 3).add(break) }
                     }
                     fun deadAddTypeArgs(): Int {
                         loop { makeList(return 4).add<Int>(break) }
                     }
                     fun deadAddArity(): Int {
                         loop { makeList(return 5).add(break, 2) }
                     }
                     fun deadInsertArity(): Int {
                         loop { makeList(return 6).insertAt(break) }
                     }
                     fun deadRemoveLastArity(): Int {
                         loop { val x = makeList(return 7).removeLast(break) }
                     }
                     fun divergingAddArityArg(xs: MutableList<Int>): Int {
                         xs.add(return 8, 2)
                     }";
    let (_, entries) = checked_entries(diverging);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert!(
            !codes.iter().any(|c| c == "L0088"),
            "diverging consume/MutableList recovery must not cascade L0088: {codes:?}"
        );
        assert_eq!(codes.len(), 8, "{codes:?}");
    }

    let completing = "fun reachableConsumeArityBreak(m: MutableMap<Int, Int>): Int {
                          loop { val r = m.consume(break) }
                      }
                      fun reachableAddArityBreak(xs: MutableList<Int>): Int {
                          loop { xs.add(1, break) }
                      }
                      fun completingRemoveLastArity(xs: MutableList<Int>): Int {
                          val x = xs.removeLast(1)
                      }";
    let (_, entries) = checked_entries(completing);
    for typed in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes.iter().filter(|c| c.as_str() == "L0088").count(),
            3,
            "{codes:?}"
        );
    }
}
