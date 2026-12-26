use super::*;

#[test]
fn value_class_map_keys_accept_copyable_enum_fields_at_each_admission_site() {
    let source = r#"
        enum class Part { Number(number: Long), Flag(enabled: Boolean, marker: Char), Empty }
        value class Key(val part: Part)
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
fn value_class_map_keys_follow_every_nested_enum_payload() {
    // Guide 03：全部字段与载荷满足 Hashable 即可作键，任何层级的浮点都使整个键不满足。
    for (declaration, hashable) in [
        ("enum class Part { Payload(raw: Float), Empty }", false),
        ("enum class Part { Payload(raw: String), Empty }", true),
        (
            "value class Inner(val x: Long)\nenum class Part { Payload(raw: Inner), Empty }",
            true,
        ),
        (
            "value class Inner(val x: Double)\nenum class Part { Payload(raw: Inner), Empty }",
            false,
        ),
        (
            "enum class Inner { Payload(raw: Long), Empty }\nenum class Part { Payload(raw: Inner), Empty }",
            true,
        ),
        (
            "enum class Inner<T> { Payload(raw: T), Empty }\nenum class Part { Payload(raw: Inner<Long>), Empty }",
            true,
        ),
        (
            "enum class Inner<T> { Payload(raw: T), Empty }\nenum class Part { Payload(raw: Inner<Float>), Empty }",
            false,
        ),
    ] {
        let source = format!(
            "{declaration}\n\
             value class Key(val part: Part)\n\
             fun signature(table: Map<Key, Int>): Unit {{}}\n\
             fun construction(): Unit {{ val table = mutableMapOf<Key, Int>() }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let expected = if hashable { 0 } else { 2 };
            assert_eq!(
                typed.diagnostics().len(),
                expected,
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
fn move_only_enum_map_keys_accept_nested_value_class_payloads() {
    let source = r#"
        enum class Inner { Number(value: Long), Empty }
        value class Part(val inner: Inner)
        enum class Key { Wrapped(part: Part), Marker(label: String) }
        fun signature(table: Map<Key, Int>): Unit {}
        fun construction(): Unit { val table = mutableMapOf<Key, Int>() }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}
