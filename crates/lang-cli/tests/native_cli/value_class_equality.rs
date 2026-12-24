use std::{ffi::OsStr, fs, path::Path};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn original_value_class_equality_probe_runs_in_both_entries() {
    assert_both_native_entries(
        include_str!("../../../../conformance/probes/p35_value_eq.ko"),
        b"veq\n",
    );
}

#[test]
fn value_class_equality_compares_recursive_fields_and_evaluates_operands_once() {
    let source = r#"
value class Point(val x: Int, val y: Int)
value class Reading(val point: Point, val weight: Double, val range: IntRange)
value class OptionalPoint(val point: Point?)

fun left(): Point { println("left"); return Point(1, 2) }
fun right(): Point { println("right"); return Point(1, 2) }
fun same(left: Point, right: Point): Boolean = left == right
fun notANumber(zero: Double): Double = zero / zero

fun main(): Unit {
    if (left() != right()) { error("equal dynamic operands") }
    val point = Point(1, 2)
    if (!same(point, Point(1, 2))) { error("equal borrowed operands") }
    if (same(point, Point(3, 2))) { error("different first field") }
    if (same(point, Point(1, 3))) { error("different second field") }
    val positive = Reading(point, 0.0, 1 .. 2)
    val negative = Reading(Point(1, 2), -0.0, 1 .. 2)
    if (positive != negative) { error("equal sign-distinct zeros") }
    if (positive == Reading(Point(2, 1), 0.0, 1 .. 2)) { error("different nested field") }
    if (positive == Reading(point, 0.0, 1 .. 3)) { error("different range") }
    val nan = Reading(point, notANumber(0.0), 1 .. 2)
    if (nan == nan) { error("unordered floating field") }
    if (OptionalPoint(null) != OptionalPoint(null)) { error("both fields absent") }
    if (OptionalPoint(point) == OptionalPoint(null)) { error("right field absent") }
    if (OptionalPoint(null) == OptionalPoint(point)) { error("left field absent") }
    if (OptionalPoint(point) != OptionalPoint(Point(1, 2))) { error("equal present fields") }
    if (OptionalPoint(point) == OptionalPoint(Point(2, 1))) { error("different present fields") }
    println("structural")
}
"#;
    assert_both_native_entries(source, b"left\nright\nstructural\n");
}

#[test]
fn equatable_value_classes_preserve_ieee_comparisons_through_nested_fields() {
    assert_both_native_entries(
        r#"
value class Point(val x: Double)
value class Sample<T>(val reading: T)
value class Measure(val point: Point, val sample: Sample<Float>)

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanFloat(zero: Float): Float = zero / zero
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val plus = Measure(Point(0.0), Sample(0f))
    val minus = Measure(Point(-0.0), Sample(-0f))
    val nanF = Measure(Point(0.0), Sample(nanFloat(0f)))
    val nanD = Measure(Point(nanDouble(0.0)), Sample(0f))
    if (!same(Point(1.5), Point(1.5)) || same(Point(1.5), Point(2.5))) { error("Double field") }
    if (plus != minus || !same(plus, minus) || different(plus, minus)) { error("signed zero") }
    if (nanF == nanF || same(nanF, nanF) || !different(nanF, nanF)) { error("Float NaN") }
    if (nanD == nanD || same(nanD, nanD) || !different(nanD, nanD)) { error("Double NaN") }
    println("floating value equality")
}
"#,
        b"floating value equality\n",
    );
}

#[test]
fn equatable_float_fields_compose_with_nullable_scalars_and_inline_enum_payloads() {
    assert_both_native_entries(
        r#"
value class Reading(val x: Double, val id: Int?)
value class Optional(val x: Double?)
value class Coordinate(val x: Double)
enum class Tag { Point(c: Coordinate), Empty }
value class Tagged(val tag: Tag, val y: Float)

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun nan(zero: Double): Double = zero / zero

fun main(): Unit {
    val reading = Reading(0.0, 3)
    if (reading != reading || !same(reading, Reading(-0.0, 3)) ||
        same(reading, Reading(0.0, null)) || same(reading, Reading(0.0, 4))) { error("optional id") }
    val missing = Optional(null)
    val unordered = Optional(nan(0.0))
    if (missing != missing || !same(missing, Optional(null)) || same(missing, Optional(0.0)) ||
        !same(Optional(-0.0), Optional(0.0)) || same(unordered, unordered)) { error("optional Double") }
    val point = Tagged(Tag.Point(Coordinate(0.0)), 1f)
    val other = Tagged(Tag.Point(Coordinate(nan(0.0))), 1f)
    if (point != point || !same(point, Tagged(Tag.Point(Coordinate(-0.0)), 1f)) ||
        same(point, Tagged(Tag.Empty, 1f)) || same(point, Tagged(Tag.Point(Coordinate(0.0)), 2f)) ||
        same(other, other)) { error("inline value payload") }
    println("nullable and enum fields")
}
"#,
        b"nullable and enum fields\n",
    );
}

#[test]
fn value_class_equality_keeps_left_value_when_right_reassigns_its_local() {
    let source = r#"
value class Point(val x: Int, val y: Int)

fun compare(change: Boolean): Boolean {
    var point = Point(1, 2)
    val same = point == if (change) { point = Point(3, 4); Point(1, 2) } else { Point(7, 8) }
    if (change && point != Point(3, 4)) { error("right operand did not reassign") }
    return same
}

fun main(): Unit {
    if (!compare(true) || compare(false)) { error("left operand was reread") }
    println("snapshot")
}
"#;
    assert_both_native_entries(source, b"snapshot\n");
}

#[test]
fn value_class_equality_compares_map_presence_fields() {
    assert_both_native_entries(
        r#"
value class OptionalCount(val value: Int?)

fun main(): Unit {
    var numbers = mutableMapOf<Int, Int>()
    numbers.put(3, 42)
    val found = OptionalCount(numbers.get(3))
    val missing = OptionalCount(numbers.get(4))
    if (found == OptionalCount(42) && missing == OptionalCount(null) && found != missing && missing != found) {
        println("map result fields")
    }
}
"#,
        b"map result fields\n",
    );
}

#[test]
fn copyable_enum_equality_reads_only_matching_payloads_and_specializes_hashable() {
    assert_both_native_entries(
        r#"
enum class Part {
    Number(value: Long), Alternate(value: Long), Flag(value: Boolean, marker: Char), Empty, Missing
}
value class Detail(val part: Part)
value class Key(val detail: Detail, val position: Int)

fun observe(label: String, value: Part): Part { println(label); return value }
fun <K: Hashable> equivalent(left: K, right: K): Boolean = left == right
fun <K: Hashable> distinct(left: K, right: K): Boolean = left != right

fun main(): Unit {
    val wide = Part.Number(4294967336L)
    val alternate = Part.Alternate(4294967336L)
    if (observe("left", wide) != observe("right", Part.Number(4294967336L))) { error("same value") }
    if (wide == Part.Number(40L)) { error("upper bits") }
    if (wide == alternate || !(wide != alternate)) { error("different tags") }
    if (Part.Empty != Part.Empty || Part.Empty == Part.Missing || Part.Empty == wide) { error("empty variants") }

    val flag = Part.Flag(true, '🦀')
    if (flag != Part.Flag(true, '🦀') || flag == Part.Flag(false, '🦀') || flag == Part.Flag(true, '界')) {
        error("scalar fields")
    }

    val original = Key(Detail(wide), 7)
    val same = Key(Detail(Part.Number(4294967336L)), 7)
    val changed = Key(Detail(alternate), 7)
    if (original != same || original == changed || original == Key(Detail(wide), 8)) { error("nested fields") }
    if (!equivalent(original, same) || equivalent(original, changed) || distinct(original, same) ||
        !distinct(original, changed) || !equivalent(wide, Part.Number(4294967336L))) {
        error("Hashable specialization")
    }
    println("enum equality")
}
"#,
        b"left\nright\nenum equality\n",
    );
}

#[test]
fn nested_copyable_enum_equality_demands_its_discriminant_without_source_ints() {
    assert_both_native_entries(
        r#"
enum class Part { Number(value: Long), Empty }
value class Key(val part: Part)

fun equivalent(left: Key, right: Key): Boolean = left == right
fun <K: Hashable> different(left: K, right: K): Boolean = left != right
fun key(value: Long): Key = Key(Part.Number(value))

fun main(): Unit {
    if (!equivalent(key(4294967336L), key(4294967336L)) ||
        !different(key(4294967336L), key(40L))) {
        error("nested enum comparison")
    }
    println("nested enum without Int operands")
}
"#,
        b"nested enum without Int operands\n",
    );
}

#[test]
fn copyable_enum_equality_compares_inline_value_class_payload_fields() {
    assert_both_native_entries(
        r#"value class Detail(val value: Long, val flag: Boolean, val marker: Char, val narrow: IntRange, val wide: LongRange)
enum class Mark { Bare(value: Long), Number(detail: Detail, code: UByte), Other(detail: Detail, code: UByte), Empty, Missing }

fun same(left: Mark, right: Mark): Boolean = left == right
fun <K: Hashable> different(left: K, right: K): Boolean = left != right
fun observe(label: String, value: Mark): Mark { println(label); return value }

fun main(): Unit {
    val detail = Detail(4294967297L, true, '🦀', 1..3, 9L..<9L)
    val normalized = Detail(4294967297L, true, '🦀', 1..<4, 5L..<5L)
    val value = Mark.Number(detail, 2u)
    val equivalent = Mark.Number(normalized, 2u)
    if (observe("left", value) != observe("right", equivalent) || !same(value, equivalent) ||
        different(value, equivalent)) { error("normalized ranges") }
    if (!different(value, Mark.Number(Detail(1L, true, '🦀', 1..3, 9L..<9L), 2u)) ||
        value == Mark.Number(Detail(4294967297L, false, '🦀', 1..3, 9L..<9L), 2u) ||
        value == Mark.Number(Detail(4294967297L, true, '界', 1..3, 9L..<9L), 2u) ||
        value == Mark.Number(Detail(4294967297L, true, '🦀', 3..5, 9L..<9L), 2u) ||
        value == Mark.Number(Detail(4294967297L, true, '🦀', 1..3, 9L..9L), 2u) ||
        value == Mark.Number(detail, 3u)) { error("declared fields") }
    if (value == Mark.Other(detail, 2u) || Mark.Empty == Mark.Missing || Mark.Empty != Mark.Empty ||
        Mark.Bare(4294967297L) == Mark.Bare(1L) || Mark.Bare(1L) != Mark.Bare(1L)) {
        error("mixed variant tags and fields")
    }
    println("enum value payload equality")
}
"#,
        b"left\nright\nenum value payload equality\n",
    );
}

#[test]
fn copyable_enum_equality_uses_ieee_for_direct_floating_payloads() {
    assert_both_native_entries(
        r#"enum class Reading { Pair(x: Float, y: Double), Other(x: Float, y: Double), Empty }
fun <T: Equatable> same(x: T, y: T): Boolean = x == y
fun <T: Equatable> different(x: T, y: T): Boolean = x != y
fun nanFloat(zero: Float): Float = zero / zero
fun nanDouble(zero: Double): Double = zero / zero

fun main() {
    val plus = Reading.Pair(0f, 0.0)
    val minus = Reading.Pair(-0f, -0.0)
    val nanF = Reading.Pair(nanFloat(0f), 0.0)
    val nanD = Reading.Pair(0f, nanDouble(0.0))
    val other = Reading.Other(0f, 0.0)
    if (plus != minus || !same(plus, minus) || different(plus, minus)) { error("signed zero") }
    if (nanF == nanF || same(nanF, nanF) || !different(nanF, nanF)) { error("Float NaN") }
    if (!(nanD != nanD) || same(nanD, nanD) || !different(nanD, nanD)) { error("Double NaN") }
    if (plus == Reading.Pair(1f, 0.0) || same(plus, Reading.Pair(0f, 1.0))) { error("field") }
    if (plus == other || !different(plus, other) || same(plus, Reading.Empty) ||
        Reading.Empty != Reading.Empty) { error("tag") }
    println("direct floating payloads")
}
"#,
        b"direct floating payloads\n",
    );
}

#[test]
fn copyable_enum_equality_uses_ieee_for_inline_value_class_payloads() {
    assert_both_native_entries(
        r#"value class Measure(val single: Float, val double: Double)
enum class Reading { Measured(value: Measure), Other(value: Measure), Empty }

fun same(left: Reading, right: Reading): Boolean = left == right
fun <T: Equatable> equal(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanFloat(zero: Float): Float = zero / zero
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val plus = Reading.Measured(Measure(0f, 0.0))
    val minus = Reading.Measured(Measure(-0f, -0.0))
    val nanF = Reading.Measured(Measure(nanFloat(0f), 0.0))
    val nanD = Reading.Measured(Measure(0f, nanDouble(0.0)))
    if (plus != minus || !same(plus, minus)) { error("signed zero") }
    if (nanF == nanF || !(nanD != nanD) || same(nanD, nanD)) { error("unordered payload") }
    if (!equal(plus, minus) || different(plus, minus)) { error("bounded signed zero") }
    if (equal(nanF, nanF) || !different(nanD, nanD)) { error("bounded NaN") }
    if (equal(plus, Reading.Other(Measure(0f, 0.0))) || equal(plus, Reading.Empty)) {
        error("same payload type, different tag")
    }
    println("enum IEEE payload equality")
}
"#,
        b"enum IEEE payload equality\n",
    );
}

#[test]
fn equatable_enum_compares_a_floating_value_or_a_distinct_scalar_enum() {
    assert_both_native_entries(
        r#"value class Measure(val x: Double)
enum class Cause { Invalid(offset: Long), Other }
enum class Mixed { First(item: Measure), Second(cause: Cause), Empty }
fun <T: Equatable> same(x: T, y: T): Boolean = x == y
fun main() {
    val plus = Mixed.First(Measure(0.0))
    val minus = Mixed.First(Measure(-0.0))
    if (plus != minus || !same(plus, minus)) { error("measure") }
    val wide = Mixed.Second(Cause.Invalid(4294967297L))
    val narrow = Mixed.Second(Cause.Invalid(1L))
    if (wide == narrow || same(wide, narrow)) { error("offset") }
    if (same(wide, Mixed.Second(Cause.Other)) || same(wide, plus)) { error("variant") }
    println("mixed enum")
}
"#,
        b"mixed enum\n",
    );
}

#[test]
fn nested_enum_equality_replays_the_original_parse_error_source() {
    assert_both_native_entries(
        r#"
import koven.text.ParseError
import koven.text.parseLong

fun equal(left: Result<Long, ParseError>, right: Result<Long, ParseError>): Boolean = left == right
fun different(left: Result<Long, ParseError>, right: Result<Long, ParseError>): Boolean = left != right

fun main(): Unit {
    val invalid = parseLong("1z")
    val sameOffset = parseLong("2q")
    if (!equal(invalid, sameOffset) || different(invalid, sameOffset)) { error("equal nested fields") }
    if (!different(invalid, parseLong("123q"))) { error("different nested fields") }
    if (equal(invalid, parseLong(""))) { error("different nested tags") }
    if (equal(invalid, parseLong("19"))) { error("different outer tags") }
    if (different(parseLong("19"), parseLong("+19"))) { error("equal outer scalar fields") }
    if (equal(parseLong("19"), parseLong("20"))) { error("different outer scalar fields") }
    println("nested parse error equality")
}
"#,
        b"nested parse error equality\n",
    );
}

#[test]
fn equatable_generic_enum_compares_distinct_nested_payload_layouts() {
    assert_both_native_entries(
        r#"import koven.text.ParseError
import koven.text.parseLong

enum class Status { Count(n: Long), Empty }
enum class Response<T, E> { Hit(value: T), Miss(error: E) }
fun <T: Equatable> same(x: T, y: T): Boolean = x == y
fun <T: Equatable> different(x: T, y: T): Boolean = x != y

fun main() {
    val invalid = parseLong("1z")
    val sameOffset = parseLong("2q")
    if (invalid != sameOffset || !same(invalid, sameOffset)) { error("same offset") }
    if (!different(invalid, parseLong("123q")) || same(invalid, parseLong(""))) { error("payload or tag") }
    if (same(invalid, parseLong("19")) || different(parseLong("19"), parseLong("+19"))) { error("result tag or value") }
    val wide: Response<Status, ParseError> = Response.Hit(Status.Count(4294967297L))
    val narrow: Response<Status, ParseError> = Response.Hit(Status.Count(1L))
    val miss: Response<Status, ParseError> = Response.Miss(ParseError.MissingDigits)
    if (wide == narrow || same(wide, narrow) || same(wide, miss)) { error("nested variants") }
    println("bounded enum equality")
}
"#,
        b"bounded enum equality\n",
    );
}

#[test]
fn equatable_value_class_compares_the_concrete_generic_enum_field() {
    assert_both_native_entries(
        r#"enum class Tag<T> { Data(value: T, ready: Boolean), Missing }
value class Reading(val tag: Tag<Long>, val weight: Float)
fun <T: Equatable> same(x: T, y: T): Boolean = x == y
fun main() {
    val a = Reading(Tag.Data(4294967297L, true), 0f)
    val b = Reading(Tag.Data(4294967297L, true), -0f)
    if (!same(a, b) || a != b) { error("equal reading") }
    if (same(a, Reading(Tag.Data(1L, true), 0f))) { error("concrete payload") }
    if (same(a, Reading(Tag.Data(4294967297L, false), 0f))) { error("second payload") }
    val missing: Tag<Long> = Tag.Missing
    if (same(a, Reading(missing, 0f))) { error("different variant") }
    if (same(a, Reading(b.tag, 1f))) { error("outer sibling") }
    println("ok")
}
"#,
        b"ok\n",
    );
}

#[test]
fn equatable_nullable_nominal_fields_compare_presence_before_payloads() {
    assert_both_native_entries(
        r#"value class Point(val x: Double)
value class Cell<T>(val value: T)
enum class Tag { Code(n: Long), Empty }
enum class Reading { Found(p: Point), Missing }
value class Row(val point: Point?, val cell: Cell<Double>?, val tag: Tag?, val reading: Reading?, val flag: Boolean)
fun <T: Equatable> same(x: T, y: T): Boolean = x == y
fun main() {
    val empty = Row(null, null, null, null, true)
    val one = Row(Point(0.0), Cell(2.0), Tag.Code(4294967297L), Reading.Found(Point(1.0)), false)
    val equal = Row(Point(-0.0), Cell(2.0), Tag.Code(4294967297L), Reading.Found(Point(1.0)), false)
    if (!same(empty, empty) || !same(one, equal) || one != equal) { error("equal") }
    if (same(empty, Row(Point(0.0), null, null, null, true))) { error("presence") }
    if (same(one, Row(Point(0.0), Cell(3.0), Tag.Code(4294967297L), Reading.Found(Point(1.0)), false))) { error("cell") }
    if (same(one, Row(Point(0.0), Cell(2.0), Tag.Code(1L), Reading.Found(Point(1.0)), false))) { error("wide code") }
    if (same(one, Row(Point(0.0), Cell(2.0), Tag.Code(4294967297L), Reading.Found(Point(2.0)), false))) { error("payload") }
    if (same(one, Row(Point(0.0), Cell(2.0), Tag.Code(4294967297L), Reading.Missing, false))) { error("variant") }
    if (same(empty, Row(null, null, null, null, false))) { error("sibling") }
    println("ok")
}
"#,
        b"ok\n",
    );
}

#[test]
fn nested_enum_equality_continues_to_the_outer_sibling_field() {
    assert_both_native_entries(
        r#"
enum class Severity { Code(code: Long), Unset }
enum class Record { Log(severity: Severity, count: Long), Empty }

fun equal(left: Record, right: Record): Boolean = left == right

fun main(): Unit {
    val left = Record.Log(Severity.Code(4294967336L), 3L)
    if (!equal(left, Record.Log(Severity.Code(4294967336L), 3L))) { error("equal fields") }
    if (equal(left, Record.Log(Severity.Code(4294967336L), 4L))) { error("outer sibling field") }
    if (equal(left, Record.Log(Severity.Code(40L), 3L))) { error("nested wide field") }
    if (equal(left, Record.Log(Severity.Unset, 3L))) { error("nested tag") }
    if (equal(left, Record.Empty)) { error("outer tag") }
    println("nested enum fields")
}
"#,
        b"nested enum fields\n",
    );
}

#[test]
fn nested_enum_equality_preserves_existing_payload_and_expansion_boundaries() {
    for (declarations, left, right) in [
        (
            "enum class Inner { Number(number: Int), Empty }\n\
             enum class Outer { First(first: Inner), Second(second: Inner) }",
            "Outer.First(Inner.Number(1))",
            "Outer.Second(Inner.Empty)",
        ),
        (
            "enum class Inner { Number(number: Float), Empty }\n\
             enum class Outer { Nested(value: Inner), Empty }",
            "Outer.Nested(Inner.Number(1f))",
            "Outer.Empty",
        ),
        (
            "enum class Inner { Number(number: Long), Empty }\n\
             enum class Middle { Nested(value: Inner), Empty }\n\
             enum class Outer { Number(x: Double), Nested(value: Middle), Empty }",
            "Outer.Number(1.0)",
            "Outer.Empty",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        let comparison = directory.join("comparison");
        let fixture = format!(
            "{declarations}\n\
             fun equal(left: Outer, right: Outer): Boolean = left == right\n\
             fun main(): Unit {{ if (equal({left}, {right})) {{ println(\"equal\") }} }}"
        );
        let build = |output: &Path| {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                output.as_os_str(),
            ])
        };
        fs::write(&source, fixture.replace("left == right", "false")).unwrap();
        let control = build(&directory.join("control"));
        assert_eq!(control.status.code(), Some(0), "{fixture}\n{control:?}");

        fs::write(&source, &fixture).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(checked.status.code(), Some(0), "{fixture}\n{checked:?}");
        let built = build(&comparison);
        assert_eq!(built.status.code(), Some(2), "{fixture}\n{built:?}");
        assert!(
            String::from_utf8_lossy(&built.stderr).contains("UnsupportedNode"),
            "{fixture}\n{built:?}"
        );
        assert!(!comparison.exists());
        assert!(!directory.join("comparison.dSYM").exists());
    }
    // SPEC-1279: MoveOnly enum `String` payload equality is now supported.
    assert_both_native_entries(
        "enum class Outer { Text(text: String), Empty }\n\
         fun equal(left: Outer, right: Outer): Boolean = left == right\n\
         fun main(): Unit { if (equal(Outer.Text(\"owned\".clone()), Outer.Empty)) { println(\"equal\") } }",
        b"",
    );
}

#[test]
fn closed_generic_floating_enum_equality_runs_direct_and_equatable_bounds() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
enum class Cause { Invalid(offset: Long), Other }
enum class Sample<A, B> { Pair(single: A, wide: B), Empty }
enum class Response<T, E> { Hit(value: T), Miss(error: E) }

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanFloat(zero: Float): Float = zero / zero
fun nanDouble(zero: Double): Double = zero / zero
fun makeLeft(): Sample<Float, Double> { println("L"); return Sample.Pair(0f, -0.0) }
fun makeRight(): Sample<Float, Double> { println("R"); return Sample.Pair(-0f, 0.0) }

fun main(): Unit {
    if (makeLeft() != makeRight()) { error("signed zero direct") }
    val pos: Sample<Float, Double> = Sample.Pair(0f, 0.0)
    val neg: Sample<Float, Double> = Sample.Pair(-0f, -0.0)
    val nanF: Sample<Float, Double> = Sample.Pair(nanFloat(0f), 1.0)
    val nanD: Sample<Float, Double> = Sample.Pair(1f, nanDouble(0.0))
    if (!same(pos, neg) || different(pos, neg)) { error("signed zero generic") }
    if (nanF == nanF || same(nanF, nanF) || !different(nanF, nanF)) { error("Float NaN") }
    if (nanD == nanD || same(nanD, nanD) || !different(nanD, nanD)) { error("Double NaN") }
    val empty: Sample<Float, Double> = Sample.Empty
    if (same(pos, empty)) { error("variant tag") }

    val r1: Response<Double, Cause> = Response.Hit(2.5)
    val r2: Response<Double, Cause> = Response.Miss(Cause.Invalid(7L))
    val hit: Response<Double, Cause> = Response.Hit(2.5)
    val miss: Response<Double, Cause> = Response.Miss(Cause.Invalid(7L))
    val nanHit: Response<Double, Cause> = Response.Hit(nanDouble(0.0))
    val xs = listOf(r1, r2)
    if (!xs.contains(hit) || xs.indexOf(miss) != 1) {
        error("collection equatable")
    }
    if (xs.contains(nanHit)) { error("NaN contains") }
    println("ok")
}
"#,
        b"L\nR\nok\n",
    );
}

#[test]
fn value_class_embedded_direct_floating_enum_fields_run_with_ieee_semantics() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
enum class Reading { Sample(single: Float, wide: Double), Empty }
enum class Boxed<T> { Value(v: T), Empty }
value class Record(val r: Reading, val optR: Reading?, val g: Boxed<Double>, val optG: Boxed<Float>?)

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanFloat(zero: Float): Float = zero / zero
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val pos = Record(Reading.Sample(0f, 0.0), Reading.Sample(-0f, -0.0), Boxed.Value(0.0), Boxed.Value(0f))
    val neg = Record(Reading.Sample(-0f, -0.0), Reading.Sample(0f, 0.0), Boxed.Value(-0.0), Boxed.Value(-0f))
    val missing = Record(Reading.Empty, null, Boxed.Empty, null)
    val nanField = Record(Reading.Sample(nanFloat(0f), 1.0), null, Boxed.Value(1.0), null)
    val nanGen = Record(Reading.Empty, null, Boxed.Value(nanDouble(0.0)), null)
    if (pos != neg || !same(pos, neg) || different(pos, neg)) { error("signed zero") }
    if (!same(missing, Record(Reading.Empty, null, Boxed.Empty, null))) { error("null/empty") }
    if (same(pos, missing)) { error("present vs null") }
    if (nanField == nanField || same(nanField, nanField) || !different(nanField, nanField)) { error("Float NaN") }
    if (nanGen == nanGen || same(nanGen, nanGen) || !different(nanGen, nanGen)) { error("Double NaN") }
    val xs = listOf(pos, missing)
    if (!xs.contains(neg) || xs.contains(nanGen)) { error("list contains") }
    println("ok")
}
"#,
        b"ok\n",
    );
}

#[test]
fn copyable_enum_equality_compares_nullable_non_float_scalar_payloads() {
    assert_both_native_entries(
        r#"enum class Opt { Num(x: Int?), Flag(b: Boolean?), Sym(c: Char?), Wide(n: Long?), Empty }

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right

fun main(): Unit {
    if (!same(Opt.Num(7), Opt.Num(7)) || same(Opt.Num(7), Opt.Num(8))) { error("present Int") }
    if (!same(Opt.Num(null), Opt.Num(null)) || same(Opt.Num(7), Opt.Num(null))) { error("null Int") }
    if (!same(Opt.Flag(true), Opt.Flag(true)) || !different(Opt.Flag(true), Opt.Flag(null))) { error("Boolean?") }
    if (!same(Opt.Sym('a'), Opt.Sym('a')) || same(Opt.Sym('a'), Opt.Sym('b'))) { error("Char?") }
    if (!same(Opt.Wide(4294967297L), Opt.Wide(4294967297L)) ||
        same(Opt.Wide(4294967297L), Opt.Wide(1L))) { error("Long?") }
    if (same(Opt.Num(null), Opt.Flag(null)) || same(Opt.Num(null), Opt.Empty)) { error("tag") }
    println("nullable scalar enum payloads")
}
"#,
        b"nullable scalar enum payloads\n",
    );
}

#[test]
fn copyable_enum_equality_compares_direct_range_payloads() {
    assert_both_native_entries(
        r#"enum class Span { Narrow(r: IntRange), Wide(r: LongRange), Empty }

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right

fun main(): Unit {
    if (!same(Span.Narrow(1..3), Span.Narrow(1..<4))) { error("normalized IntRange") }
    if (!different(Span.Narrow(1..3), Span.Narrow(1..4))) { error("different IntRange") }
    if (!same(Span.Wide(9L..<9L), Span.Wide(5L..<5L))) { error("empty LongRange") }
    if (same(Span.Wide(1L..3L), Span.Wide(1L..4L))) { error("different LongRange") }
    if (same(Span.Narrow(1..3), Span.Empty) || same(Span.Narrow(1..3), Span.Wide(1L..3L))) { error("tag") }
    println("range enum payloads")
}
"#,
        b"range enum payloads\n",
    );
}

#[test]
fn copyable_enum_equality_compares_unit_payloads() {
    assert_both_native_entries(
        r#"enum class UnitPay { Empty, HasUnit(u: Unit), Pair(u: Unit, code: Int) }

fun noop() {}
fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right

fun main(): Unit {
    val a = UnitPay.HasUnit(noop())
    val b = UnitPay.HasUnit(noop())
    if (a != b || !same(a, b) || different(a, b)) { error("Unit payload equality") }
    if (same(a, UnitPay.Empty) || !different(a, UnitPay.Empty)) { error("tag") }
    val p1 = UnitPay.Pair(noop(), 7)
    val p2 = UnitPay.Pair(noop(), 7)
    val p3 = UnitPay.Pair(noop(), 8)
    if (!same(p1, p2) || same(p1, p3) || same(p1, a)) { error("Unit + Int payload") }
    println("unit enum payloads")
}
"#,
        b"unit enum payloads\n",
    );
}

#[test]
fn value_class_embedded_enum_equality_compares_unit_payloads() {
    assert_both_native_entries(
        r#"enum class UnitPay { Empty, HasUnit(u: Unit), Pair(u: Unit, code: Int) }
value class BoxU(val p: UnitPay, val k: Int)

fun noop() {}
fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right

fun main(): Unit {
    val a = BoxU(UnitPay.HasUnit(noop()), 1)
    val b = BoxU(UnitPay.HasUnit(noop()), 1)
    if (a != b || !same(a, b) || different(a, b)) { error("embedded Unit payload equality") }
    if (same(a, BoxU(UnitPay.Empty, 1)) || same(a, BoxU(UnitPay.HasUnit(noop()), 2))) { error("tag or sibling") }
    val p1 = BoxU(UnitPay.Pair(noop(), 7), 3)
    val p2 = BoxU(UnitPay.Pair(noop(), 7), 3)
    val p3 = BoxU(UnitPay.Pair(noop(), 8), 3)
    if (!same(p1, p2) || same(p1, p3)) { error("embedded Unit + Int payload") }
    println("embedded unit enum payloads")
}
"#,
        b"embedded unit enum payloads\n",
    );
}

#[test]
fn copyable_enum_equality_compares_nullable_scalar_and_float_payloads() {
    assert_both_native_entries(
        r#"enum class OptF { Num(x: Double?), Single(y: Float?), Tag(n: Int?), Empty }
value class BoxOptF(val o: OptF, val k: Int)

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanDouble(zero: Double): Double = zero / zero
fun nanFloat(zero: Float): Float = zero / zero

fun main(): Unit {
    if (!same(OptF.Num(0.0), OptF.Num(-0.0)) || OptF.Num(0.0) != OptF.Num(-0.0)) { error("Double -0.0") }
    if (!same(OptF.Num(null), OptF.Num(null)) || same(OptF.Num(null), OptF.Num(0.0))) { error("Double null") }
    if (same(OptF.Num(nanDouble(0.0)), OptF.Num(nanDouble(0.0))) || !different(OptF.Num(nanDouble(0.0)), OptF.Num(nanDouble(0.0)))) { error("Double NaN") }
    if (!same(OptF.Single(0f), OptF.Single(-0f)) || same(OptF.Single(null), OptF.Single(0f))) { error("Float") }
    if (same(OptF.Single(nanFloat(0f)), OptF.Single(nanFloat(0f)))) { error("Float NaN") }
    if (!same(OptF.Tag(null), OptF.Tag(null)) || !same(OptF.Tag(7), OptF.Tag(7)) || same(OptF.Tag(null), OptF.Tag(7))) { error("Int?") }
    if (same(OptF.Num(null), OptF.Empty) || same(OptF.Num(null), OptF.Tag(null))) { error("tag") }
    val b1 = BoxOptF(OptF.Num(0.0), 1)
    val b2 = BoxOptF(OptF.Num(-0.0), 1)
    val b3 = BoxOptF(OptF.Num(null), 1)
    if (!same(b1, b2) || same(b1, b3) || same(b1, BoxOptF(OptF.Num(0.0), 2))) { error("embedded") }
    println("nullable enum payloads")
}
"#,
        b"nullable enum payloads\n",
    );
}

#[test]
fn closed_generic_enum_equality_supports_unit_and_nullable_scalar_float_payloads() {
    assert_both_native_entries(
        r#"enum class Opt<T> { Some(value: T), Empty }
value class WrapDouble(val opt: Opt<Double?>, val k: Int)
value class WrapUnit(val opt: Opt<Unit>, val k: Int)

fun noop() {}
fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val dPos: Opt<Double?> = Opt.Some(0.0)
    val dNeg: Opt<Double?> = Opt.Some(-0.0)
    val dNull: Opt<Double?> = Opt.Some(null)
    val dEmpty: Opt<Double?> = Opt.Empty
    val dNan: Opt<Double?> = Opt.Some(nanDouble(0.0))
    if (!same(dPos, dNeg) || dPos != dNeg) { error("Opt<Double?> signed zero") }
    if (!same(dNull, dNull) || same(dNull, dPos) || same(dNull, dEmpty)) { error("Opt<Double?> null") }
    if (same(dNan, dNan) || !different(dNan, dNan)) { error("Opt<Double?> NaN") }

    val u1: Opt<Unit> = Opt.Some(noop())
    val u2: Opt<Unit> = Opt.Some(noop())
    val uEmpty: Opt<Unit> = Opt.Empty
    if (!same(u1, u2) || same(u1, uEmpty)) { error("Opt<Unit>") }

    val i1: Opt<Int?> = Opt.Some(7)
    val i2: Opt<Int?> = Opt.Some(7)
    val iNull: Opt<Int?> = Opt.Some(null)
    val iNull2: Opt<Int?> = Opt.Some(null)
    if (!same(i1, i2) || same(i1, iNull) || !same(iNull, iNull2)) { error("Opt<Int?>") }

    val w1 = WrapDouble(Opt.Some(0.0), 1)
    val w2 = WrapDouble(Opt.Some(-0.0), 1)
    val w3 = WrapDouble(Opt.Some(null), 1)
    if (!same(w1, w2) || same(w1, w3) || same(w1, WrapDouble(Opt.Some(0.0), 2))) { error("WrapDouble") }

    val wu1 = WrapUnit(Opt.Some(noop()), 2)
    val wu2 = WrapUnit(Opt.Some(noop()), 2)
    val wuEmpty = WrapUnit(Opt.Empty, 2)
    if (!same(wu1, wu2) || same(wu1, wuEmpty)) { error("WrapUnit") }

    println("generic unit and nullable enum payloads")
}
"#,
        b"generic unit and nullable enum payloads\n",
    );
}

#[test]
fn copyable_enum_value_class_payload_supports_nullable_scalar_and_float_fields() {
    assert_both_native_entries(
        r#"value class Reading(val x: Double?, val tag: Int?, val span: IntRange)
enum class Ev { Got(reading: Reading), Empty }
value class BoxEv(val ev: Ev, val k: Int)

fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val a = Ev.Got(Reading(0.0, 3, 1..3))
    val b = Ev.Got(Reading(-0.0, 3, 1..<4))
    val c = Ev.Got(Reading(null, null, 1..3))
    val nan = Ev.Got(Reading(nanDouble(0.0), 3, 1..3))
    if (!same(a, b) || a != b) { error("signed zero and range") }
    if (same(a, c) || !same(c, Ev.Got(Reading(null, null, 1..3)))) { error("null fields") }
    if (same(nan, nan) || !different(nan, nan)) { error("NaN field") }
    if (same(a, Ev.Empty)) { error("tag") }
    val boxA = BoxEv(a, 1)
    val boxB = BoxEv(b, 1)
    if (!same(boxA, boxB) || same(boxA, BoxEv(c, 1)) || same(boxA, BoxEv(a, 2))) { error("embedded") }
    println("enum value class nullable fields")
}
"#,
        b"enum value class nullable fields\n",
    );
}

#[test]
fn generic_value_class_nested_nominal_fields_satisfy_equatable() {
    assert_both_native_entries(
        r#"enum class Opt<T> { Some(value: T), Empty }
value class Wrap<T>(val opt: Opt<T>, val k: Int)
value class WrapOpt<T>(val opt: Opt<T>?, val k: Int)
value class Outer<T>(val wrap: Wrap<T>)

fun noop() {}
fun <T: Equatable> same(left: T, right: T): Boolean = left == right
fun <T: Equatable> different(left: T, right: T): Boolean = left != right
fun nanDouble(zero: Double): Double = zero / zero

fun main(): Unit {
    val dPos: Wrap<Double?> = Wrap(Opt.Some(0.0), 1)
    val dNeg: Wrap<Double?> = Wrap(Opt.Some(-0.0), 1)
    val dNull: Wrap<Double?> = Wrap(Opt.Some(null), 1)
    val dEmpty: Wrap<Double?> = Wrap(Opt.Empty, 1)
    val dNan: Wrap<Double?> = Wrap(Opt.Some(nanDouble(0.0)), 1)
    if (!same(dPos, dNeg) || dPos != dNeg) { error("Wrap<Double?> signed zero") }
    val dNull2: Wrap<Double?> = Wrap(Opt.Some(null), 1)
    if (same(dPos, dNull) || same(dNull, dEmpty) || !same(dNull, dNull2)) { error("Wrap<Double?> null") }
    if (same(dNan, dNan) || !different(dNan, dNan)) { error("Wrap<Double?> NaN") }

    val u1: Wrap<Unit> = Wrap(Opt.Some(noop()), 2)
    val u2: Wrap<Unit> = Wrap(Opt.Some(noop()), 2)
    val uEmpty: Wrap<Unit> = Wrap(Opt.Empty, 2)
    if (!same(u1, u2) || same(u1, uEmpty) || same(u1, Wrap(Opt.Some(noop()), 3))) { error("Wrap<Unit>") }

    val opt1: WrapOpt<Int?> = WrapOpt(Opt.Some(7), 1)
    val opt2: WrapOpt<Int?> = WrapOpt(Opt.Some(7), 1)
    val optNull: WrapOpt<Int?> = WrapOpt(null, 1)
    val optNull2: WrapOpt<Int?> = WrapOpt(null, 1)
    val optSomeNull: WrapOpt<Int?> = WrapOpt(Opt.Some(null), 1)
    if (!same(opt1, opt2) || same(opt1, optNull) || same(optNull, optSomeNull) || !same(optNull, optNull2)) {
        error("WrapOpt<Int?>")
    }

    val o1: Outer<Double?> = Outer(Wrap(Opt.Some(0.0), 4))
    val o2: Outer<Double?> = Outer(Wrap(Opt.Some(-0.0), 4))
    val o3: Outer<Double?> = Outer(Wrap(Opt.Some(null), 4))
    if (!same(o1, o2) || same(o1, o3)) { error("Outer<Double?>") }

    println("generic nested nominal equatable")
}
"#,
        b"generic nested nominal equatable\n",
    );
}

#[test]
fn enum_nullable_range_payload_and_inline_value_class_equality_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Span(val r: IntRange?)
enum class Tok { R(r: IntRange?), L(r: LongRange?), S(s: Span), End }
fun main(): Unit {
    val a = Tok.R(1..3)
    val b = Tok.R(1..3)
    val c = Tok.R(1..4)
    val n = Tok.R(null)
    val n2 = Tok.R(null)
    if (a != b || a == c || a == n || n != n2 || a == Tok.End) { error("IntRange?") }

    val la = Tok.L(1L..3L)
    val lb = Tok.L(1L..3L)
    val ln = Tok.L(null)
    if (la != lb || la == ln || ln != Tok.L(null)) { error("LongRange?") }

    val sa = Tok.S(Span(2..5))
    val sb = Tok.S(Span(2..5))
    val sn = Tok.S(Span(null))
    if (sa != sb || sa == sn || sn != Tok.S(Span(null))) { error("Span") }

    println("enum nullable range eq ok")
}
"#,
        b"enum nullable range eq ok\n",
    );
}

#[test]
fn enum_nested_non_generic_value_class_payload_equality_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Inner(val x: Int, val r: IntRange?)
value class Outer(val inner: Inner, val flag: Boolean)
enum class Tok { W(o: Outer), End }
fun main(): Unit {
    val a = Tok.W(Outer(Inner(1, 2..4), true))
    val b = Tok.W(Outer(Inner(1, 2..4), true))
    val c = Tok.W(Outer(Inner(2, 2..4), true))
    val d = Tok.W(Outer(Inner(1, null), true))
    val e = Tok.W(Outer(Inner(1, 2..4), false))
    if (a != b || a == c || a == d || a == e || a == Tok.End) { error("nested value class payload") }
    println("enum nested value class eq ok")
}
"#,
        b"enum nested value class eq ok\n",
    );
}
