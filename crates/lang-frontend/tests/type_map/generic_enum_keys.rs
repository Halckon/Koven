use super::checked_entries;

#[test]
fn concrete_generic_enum_keys_share_signature_constructor_and_bound_admission() {
    let source = r#"
        enum class Key<Unused, T> { Code(value: T), Fixed(flag: Boolean), Empty }
        fun <K: Hashable> accept(key: K): Unit {}
        fun collection(key: Key<Double, Char>): Map<Key<Double, Char>, Int> {
            accept(key)
            return mapOf<Key<Double, Char>, Int>()
        }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_generic_enum_keys_reject_unsupported_payloads() {
    for (declarations, key) in [
        ("enum class Key<T> { Code(value: T), Empty }", "Key<Float>"),
        ("enum class Key<T> { Code(value: T), Empty }", "Key<String>"),
        (
            "value class Inner<T>(val value: T)\nenum class Key<T> { Code(value: Inner<T>), Empty }",
            "Key<Int>",
        ),
        (
            "enum class Inner { Code(value: Int), Empty }\nenum class Key<T> { Code(value: Inner), Empty }",
            "Key<Int>",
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
fn generic_enum_keys_reject_open_instantiations_even_with_hashable_bound() {
    let source = r#"
        enum class Key<T> { Code(value: T), Empty }
        fun <T: Hashable> bad(table: Map<Key<T>, Int>): Unit {}
    "#;
    let (sources, entries) = checked_entries(source);
    for typed in entries {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code().to_string(), "L0161");
        assert_eq!(
            sources.slice(diagnostics[0].primary_span()).unwrap(),
            "Key<T>"
        );
    }
}
