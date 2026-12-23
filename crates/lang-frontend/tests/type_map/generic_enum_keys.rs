use super::checked_entries;

#[test]
fn enum_equatable_bounds_accept_direct_floating_payloads_and_supported_siblings() {
    let source = r#"
        enum class Reading { Sample(single: Float, wide: Double), Empty }
        value class Measure(val x: Double)
        enum class Cause { Invalid(offset: Long), Other }
        enum class Mixed { Sample(x: Double, detail: Measure), Failed(cause: Cause), Empty }
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun compare(x: Holder<Reading>, y: Reading): Boolean = same(x.item, y)
        fun mixed(x: Holder<Mixed>, y: Mixed): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn enum_equatable_bounds_accept_inline_floating_value_payloads() {
    let source = r#"
        value class Measure(val x: Float, val y: Double, val range: IntRange)
        enum class Reading { Measured(value: Measure, id: Long), Empty }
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
fn enum_equatable_bounds_keep_one_scalar_enum_sibling_of_a_floating_value() {
    let source = r#"
        value class Measure(val weight: Double)
        enum class Cause { Invalid(offset: Long), Other }
        enum class Mixed { Measured(item: Measure), Failed(cause: Cause), Empty }
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun compare(x: Holder<Mixed>, y: Mixed): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn enum_equatable_bounds_check_concrete_nested_payloads_by_type_identity() {
    let source = r#"
        enum class Status { Count(n: Long), Empty }
        enum class Cause { Invalid(offset: Int), Other }
        enum class Response<T, E> { Hit(value: T), Miss(error: E) }
        enum class Phantom<Unused, T> { Item(value: T), Empty }
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun compare(x: Holder<Response<Long, Cause>>, y: Response<Long, Cause>): Boolean =
            same(x.item, y)
        fun both(x: Response<Status, Cause>): Boolean = same(x, x)
        fun once(x: Phantom<Cause, Cause>): Boolean = same(x, x)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn enum_equatable_bounds_preserve_hashable_and_native_layout_limits() {
    let source = r#"
        value class Measure(val weight: Double)
        enum class Reading { Measured(item: Measure), Empty }
        enum class Owned { Measured(item: Measure), Label(text: String) }
        enum class Cause { Invalid(offset: Int), Other }
        enum class Repeated { First(x: Cause), Second(y: Cause), Sample(item: Measure) }
        enum class Nested { Wrapped(cause: Cause), Other }
        enum class TooDeep { Failed(n: Nested), Sample(item: Measure) }
        enum class Floating { Sample(f: Float), Other }
        enum class Labelled { Sample(x: Double), Label(text: String) }
        enum class Duplicate { First(x: Cause), Second(y: Cause), Sample(x: Float) }
        enum class Response<T, E> { Hit(value: T), Miss(error: E) }
        enum class Twice<T> { First(x: T), Second(y: T) }
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(item: T): Boolean = item == item
        fun <K: Hashable> hash(key: K): Unit {}
        fun badMap(a: Map<Reading, Int>, b: MutableMap<Response<Long, Cause>, Int>) {}
        fun badKeys(a: Map<Floating, Int>) { val other = mutableMapOf<Floating, Int>() }
        fun repeated(x: Holder<Response<Cause, Cause>>) {}
        fun bad(a: Reading, b: Response<Long, Cause>, owned: Owned, mixed: Repeated, deep: TooDeep,
                dup: Response<Cause, Cause>, twice: Twice<Cause>, unsupported: Response<Long, Floating>,
                labelled: Labelled, duplicate: Duplicate, generic: Response<Long, Double>) {
            hash(a)
            hash(b)
            same(owned)
            same(mixed)
            same(deep)
            same(dup)
            same(twice)
            same(unsupported)
            same(labelled)
            same(duplicate)
            hash(generic)
        }
    "#;
    let (sources, entries) = checked_entries(source);
    for typed in entries {
        let diagnostics = typed.diagnostics();
        let expected = [
            "Reading",
            "Response<Long, Cause>",
            "Floating",
            "Floating",
            "Response<Cause, Cause>",
            "a",
            "b",
            "owned",
            "mixed",
            "deep",
            "dup",
            "twice",
            "unsupported",
            "labelled",
            "duplicate",
            "generic",
        ];
        assert_eq!(diagnostics.len(), expected.len(), "{diagnostics:?}");
        for (diagnostic, primary) in diagnostics.iter().zip(expected) {
            assert_eq!(diagnostic.code().to_string(), "L0161");
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), primary);
        }
    }
}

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
        (
            "value class Inner<T>(val value: T)\nenum class Key<T> { Code(value: Inner<T>), Empty }",
            "Key<Int>",
        ),
        (
            "enum class Inner { Code(value: Int), Empty }\nenum class Key<T> { Code(value: Inner), Empty }",
            "Key<Int>",
        ),
        (
            "value class Bad(val x: Double)\nenum class Key<T> { Code(value: T), Empty }",
            "Key<Bad>",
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

#[test]
fn enum_equatable_bounds_accept_closed_generic_floating_payloads() {
    let source = r#"
        enum class Cause { Invalid(offset: Long), Other }
        enum class Sample<A, B> { Pair(single: A, wide: B), Empty }
        enum class Response<T, E> { Hit(value: T), Miss(error: E) }
        class Holder<T: Equatable>(val item: T)
        fun <T: Equatable> same(x: T, y: T): Boolean = x == y
        fun checkFloat(x: Holder<Sample<Float, Double>>, y: Sample<Float, Double>): Boolean = same(x.item, y)
        fun checkMixed(x: Holder<Response<Long, Double>>, y: Response<Long, Double>): Boolean = same(x.item, y)
        fun checkSibling(x: Holder<Response<Double, Cause>>, y: Response<Double, Cause>): Boolean = same(x.item, y)
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_generic_enum_keys_with_string_payload_satisfy_hashable_admission() {
    let source = r#"
        enum class Key<T> { Code(value: T), Empty }
        fun <K: Hashable> accept(key: K): Unit {}
        fun collection(key: Key<String>): Map<Key<String>, Int> {
            accept(key)
            return mapOf<Key<String>, Int>()
        }
        fun mutable(): MutableMap<Key<String>, Int> = mutableMapOf<Key<String>, Int>()
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn concrete_generic_enum_keys_with_value_class_payload_satisfy_hashable_admission() {
    let source = r#"
        value class Tag(val a: Int, val b: Boolean)
        enum class Key<T> { Code(value: T), Empty }
        fun <K: Hashable> accept(key: K): Unit {}
        fun collection(key: Key<Tag>): Map<Key<Tag>, Int> {
            accept(key)
            return mapOf<Key<Tag>, Int>()
        }
        fun mutable(): MutableMap<Key<Tag>, Int> = mutableMapOf<Key<Tag>, Int>()
    "#;
    for typed in checked_entries(source).1 {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}
