use super::checked_entries;

#[test]
fn concrete_generic_value_keys_share_signature_body_and_bound_admission() {
    let source = r#"
        value class Tag(val flag: Boolean)
        value class Key<Unused, T>(val field: T, val tag: Tag)

        fun <K: Hashable> accept(key: K): Unit {}
        fun collection(key: Key<Double, Int>): Map<Key<Double, Int>, Int> {
            accept(key)
            return mapOf<Key<Double, Int>, Int>()
        }
        fun nullablePhantom(key: Key<Int?, Int>): Map<Key<Int?, Int>, Int> {
            accept(key)
            return mapOf<Key<Int?, Int>, Int>()
        }

        value class Inner<T>(val field: T)
        value class Fixed<Unused>(val inner: Inner<Long>, val tag: Int)
        fun fixed(key: Fixed<Int>): Map<Fixed<Int>, Int> {
            accept(key)
            return mapOf<Fixed<Int>, Int>()
        }

        value class Outer(val inner: Inner<Long>, val tag: Int)
        value class Wrapper(val outer: Outer)
        fun wrapped(key: Wrapper): Map<Wrapper, Int> {
            accept(key)
            return mapOf<Wrapper, Int>()
        }
        value class OwnedOuter(val inner: Inner<Long>, val label: String)
        fun owned(key: OwnedOuter): Map<OwnedOuter, Int> = mapOf<OwnedOuter, Int>()
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_generic_value_keys_require_supported_hashable_field_layouts() {
    for (declarations, key) in [
        ("value class Key<T>(val field: T)", "Key<Double>"),
        ("value class Key<T>(val field: T)", "Key<Int?>"),
        ("value class Key<T>(val field: T)", "Key<String>"),
        (
            "value class Inner<T>(val field: T)\nvalue class Key<T>(val field: Inner<T>)",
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
fn generic_value_keys_require_closed_type_arguments_even_with_a_bound() {
    let source = r#"
        value class Key<T>(val field: T)
        value class Phantom<T>(val field: Int)
        fun <T: Hashable> bad(table: Map<Key<T>, Int>): Unit {}
        fun <T: Hashable> badPhantom(table: Map<Phantom<T?>, Int>): Unit {}
    "#;
    let (sources, entries) = checked_entries(source);
    for typed in entries {
        let diagnostics = typed.diagnostics();
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        for (diagnostic, key) in diagnostics.iter().zip(["Key<T>", "Phantom<T?>"]) {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), key);
        }
    }
}

#[test]
fn composite_generic_value_keys_keep_copyability_and_enum_boundaries() {
    for declarations in [
        "value class Outer(val key: Key<Double>)",
        "value class Outer(val key: Key<String>, val label: String)",
        "enum class Outer { Keyed(key: Key<Int>), Empty }",
        "enum class Choice<T> { Picked(value: T), Empty }\nvalue class Outer(val key: Choice<Int>)",
    ] {
        let source = format!(
            "value class Key<T>(val value: T)\n\
             {declarations}\n\
             fun bad(table: Map<Outer, Int>): Unit {{}}\n\
             fun badConstruction(): Unit {{ val table = mutableMapOf<Outer, Int>() }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let diagnostics = typed.diagnostics();
            assert_eq!(diagnostics.len(), 2, "{source}: {diagnostics:?}");
            for diagnostic in diagnostics {
                assert_eq!(diagnostic.code().to_string(), "L0161");
                assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "Outer");
            }
        }
    }
}
