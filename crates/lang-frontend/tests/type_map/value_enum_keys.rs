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
fn value_class_map_keys_keep_the_enum_field_layout_boundary() {
    for declaration in [
        "enum class Part { Payload(raw: Float), Empty }",
        "enum class Part { Payload(raw: String), Empty }",
        "value class Inner(val x: Long)\n         enum class Part { Payload(raw: Inner), Empty }",
        "enum class Inner { Payload(raw: Long), Empty }\n         enum class Part { Payload(raw: Inner), Empty }",
        "enum class Inner<T> { Payload(raw: T), Empty }\n         enum class Part { Payload(raw: Inner<Long>), Empty }",
    ] {
        let source = format!(
            "{declaration}\n             value class Key(val part: Part)\n             fun invalid(table: Map<Key, Int>): Unit {{}}\n             fun invalidConstruction(): Unit {{ val table = mutableMapOf<Key, Int>() }}"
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
fn move_only_enum_map_keys_keep_the_value_class_payload_boundary() {
    let source = r#"
        enum class Inner { Number(value: Long), Empty }
        value class Part(val inner: Inner)
        enum class Key { Wrapped(part: Part), Marker(label: String) }
        fun invalid(table: Map<Key, Int>): Unit {}
        fun invalidConstruction(): Unit { val table = mutableMapOf<Key, Int>() }
    "#;
    let (sources, entries) = checked_entries(source);
    for typed in entries {
        assert_eq!(typed.diagnostics().len(), 2, "{:?}", typed.diagnostics());
        for diagnostic in typed.diagnostics() {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "Key");
        }
    }
}
