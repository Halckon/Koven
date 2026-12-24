use super::checked_entries;

#[test]
fn floating_value_fields_satisfy_equatable_signatures_and_calls() {
    let source = r#"
        value class Sample<T>(val reading: T)
        value class Measure(val sample: Sample<Float>, val weight: Double, val id: Int?)
        value class Coordinate(val x: Double)
        enum class Tag { Point(c: Coordinate), Empty }
        value class Tagged(val tag: Tag, val y: Float)
        value class Optional(val x: Double?)
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun compare(x: Holder<Measure>, y: Measure): Boolean = same(x.item, y)
        fun tagged(x: Holder<Tagged>, y: Tagged): Boolean = same(x.item, y)
        fun optional(x: Holder<Optional>, y: Optional): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_enum_fields_preserve_equatable_signatures_and_calls() {
    // The same concrete enum payload already supports direct equality in this value class.
    let source = r#"
        enum class Tag<T> { Data(value: T, ready: Boolean), Missing }
        value class Reading(val tag: Tag<Int>, val weight: Float)
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun direct(x: Reading, y: Reading): Boolean = x == y
        fun compare(x: Holder<Reading>, y: Reading): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn nullable_nominal_fields_share_the_equatable_bound_of_their_stored_value() {
    // A closed Row can already compare these fields directly, including missing payloads.
    let source = r#"
        value class Point(val x: Double)
        value class Cell<T>(val value: T)
        enum class Tag { Code(n: Long), Empty }
        enum class Reading { Found(p: Point), Missing }
        value class Row(val point: Point?, val cell: Cell<Double>?, val tag: Tag?, val reading: Reading?, val flag: Boolean)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        class Holder<T: Equatable>(val item: T)
        fun compare(x: Holder<Row>, y: Row): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn floating_value_fields_do_not_widen_hashable_or_enum_layouts() {
    let source = r#"
        value class Measure(val weight: Double)
        value class Named(val sample: Measure, val label: String)
        enum class Choice { Present(value: Float), Missing }
        enum class Tag<T> { Item(value: T), Empty }
        value class Labelled(val tag: Tag<Int>, val label: String)
        value class Number(val n: Int)
        value class Optional(val value: Number?)
        fun <K: Hashable> hashed(key: K): Unit {}
        fun <T: Equatable> compare(x: T): Boolean = x == x
        fun badMap(table: Map<Measure, Int>): Unit {}
        fun badOptional(table: Map<Optional, Int>, item: Optional): Unit { hashed(item) }
        fun invalid(measure: Measure, named: Named, choice: Choice, labelled: Labelled): Unit {
            hashed(measure)
            hashed(named)
            hashed(choice)
            compare(labelled)
        }
        // SPEC-1306: a MoveOnly value class with floating fields satisfies `Equatable`, not `Hashable`.
        fun accepted(named: Named): Boolean = compare(named)
    "#;
    let (sources, entries) = checked_entries(source);
    for typed in entries {
        let diagnostics = typed.diagnostics();
        let expected = [
            // SPEC-1306：含浮点的 MoveOnly 值类 `named` 已满足 `Equatable`。
            "Measure", "Optional", "item", "measure", "choice", "labelled",
        ];
        assert_eq!(diagnostics.len(), expected.len(), "{diagnostics:?}");
        for (diagnostic, primary) in diagnostics.iter().zip(expected) {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), primary);
        }
    }
}

#[test]
fn embedded_enum_payloads_and_nullable_fields_keep_native_equality_boundaries() {
    for (declaration, field) in [
        ("enum class E<T> { Item(x: T), Empty }", "E<String>"),
        (
            "value class C<T>(val x: T)\nenum class E { Item(c: C<Double>), Empty }",
            "E",
        ),
        (
            "value class D(val x: Double)\nvalue class C(val d: D)\nenum class E { Item(c: C), Empty }",
            "E",
        ),
    ] {
        let source = format!(
            "{declaration}\nvalue class V(val tag: {field}, val y: Float)\n\
             fun <T: Equatable> compare(x: T): Boolean = x == x\n\
             fun invalid(value: V): Boolean = compare(value)"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let diagnostics = typed.diagnostics();
            assert_eq!(diagnostics.len(), 1, "{source}: {diagnostics:?}");
            assert_eq!(diagnostics[0].code().to_string(), "L0161");
            assert_eq!(
                sources.slice(diagnostics[0].primary_span()).unwrap(),
                "value"
            );
        }
    }
    // SPEC-1304/1306：MoveOnly 可空字段与浮点字段可以共存，仍按字段结构比较。
    for (declaration, field) in [("", "String?"), ("value class C(val text: String)", "C?")] {
        let source = format!(
            "{declaration}\nvalue class V(val tag: {field}, val y: Float)\n\
             fun <T: Equatable> compare(x: T): Boolean = x == x\n\
             fun valid(value: V): Boolean = compare(value)"
        );
        for typed in checked_entries(&source).1 {
            assert!(
                typed.diagnostics().is_empty(),
                "{source}: {:?}",
                typed.diagnostics()
            );
        }
    }
    // SPEC-1272: Copyable nullable `IntRange?` fields now satisfy `Equatable`.
    // SPEC-1304/1306: MoveOnly value classes with `String?` or nullable MoveOnly value class
    // fields next to a floating field satisfy `Equatable`, but the floating field keeps them
    // out of `Hashable` and `Map` keys.
    for (declaration, field) in [
        ("", "IntRange?"),
        ("", "String?"),
        ("value class C(val text: String)", "C?"),
    ] {
        let source = format!(
            "{declaration}\nvalue class V(val tag: {field}, val y: Float)\n\
             fun <T: Equatable> compare(x: T): Boolean = x == x\n\
             fun valid(value: V): Boolean = compare(value)"
        );
        let (_, entries) = checked_entries(&source);
        for typed in entries {
            assert!(
                typed.diagnostics().is_empty(),
                "{source}: {:?}",
                typed.diagnostics()
            );
        }
        let source = format!(
            "{declaration}\nvalue class V(val tag: {field}, val y: Float)\n\
             fun <K: Hashable> hashed(key: K): Unit {{}}\n\
             fun invalid(table: Map<V, Int>, value: V): Unit {{ hashed(value) }}"
        );
        let (sources, entries) = checked_entries(&source);
        for typed in entries {
            let diagnostics = typed.diagnostics();
            assert_eq!(diagnostics.len(), 2, "{source}: {diagnostics:?}");
            for (diagnostic, primary) in diagnostics.iter().zip(["V", "value"]) {
                assert_eq!(diagnostic.code().to_string(), "L0161");
                assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), primary);
            }
        }
    }
}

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

#[test]
fn value_class_embedded_direct_floating_enum_fields_satisfy_equatable_not_hashable() {
    let ok_source = r#"
        enum class Reading { Sample(single: Float, wide: Double), Empty }
        enum class Boxed<T> { Value(v: T), Empty }
        value class Record(val r: Reading, val optR: Reading?, val g: Boxed<Double>, val optG: Boxed<Float>?)
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun compare(x: Holder<Record>, y: Record): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(ok_source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
    let bad_source = r#"
        enum class Reading { Sample(single: Float), Empty }
        enum class Boxed<T> { Value(v: T), Empty }
        value class Record(val r: Reading, val g: Boxed<Double>?)
        fun <K: Hashable> hashed(key: K): Unit {}
        fun bad(table: Map<Record, Int>, item: Record): Unit { hashed(item) }
    "#;
    let (sources, entries) = checked_entries(bad_source);
    for typed in entries {
        let diagnostics = typed.diagnostics();
        let expected = ["Record", "item"];
        assert_eq!(diagnostics.len(), expected.len(), "{diagnostics:?}");
        for (diagnostic, primary) in diagnostics.iter().zip(expected) {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), primary);
        }
    }
}

#[test]
fn value_class_embedded_floating_generic_enum_with_sub_enum_satisfies_equatable() {
    let ok_source = r#"
        enum class Cause { Invalid(offset: Long), Other }
        enum class Response<T, E> { Hit(value: T), Miss(error: E) }
        value class Record(val result: Response<Double, Cause>, val optResult: Response<Double, Cause>?)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun direct(x: Record, y: Record): Boolean = x == y
        fun generic(x: Record, y: Record): Boolean = same(x, y)
    "#;
    for typed in checked_entries(ok_source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_generic_move_only_value_keys_with_string_satisfy_hashable_admission() {
    let source = r#"
        value class Key<T>(val field: T)
        value class Outer(val key: Key<String>, val label: String)
        fun <K: Hashable> accept(key: K): Unit {}
        fun direct(key: Key<String>): Map<Key<String>, Int> {
            accept(key)
            return mapOf<Key<String>, Int>()
        }
        fun composite(outer: Outer): Map<Outer, Int> {
            accept(outer)
            return mapOf<Outer, Int>()
        }
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}
