use super::assert_both_native_entries;

#[test]
fn container_get_or_null_distinguishes_present_unit_from_missing() {
    assert_both_native_entries(
        r#"
fun unitAt(items: List<Unit>, index: Int): Unit? {
    return items.getOrNull(index)
}
fun main(): Unit {
    val items = listOf(println("unit payload"))
    val hit = unitAt(items, 0)
    if (hit == null) { error("unit hit") }
    if (unitAt(items, -1) != null || unitAt(items, 1) != null) { error("unit miss") }
    val empty = mutableListOf<Unit>()
    if (empty.getOrNull(0) != null) { error("empty") }
    println("unit bounds")
}
"#,
        b"unit payload\nunit bounds\n",
    );
}

#[test]
fn container_get_or_null_copies_enum_case_and_payload() {
    assert_both_native_entries(
        r#"
enum class Code { None, Number(value: Int) }
fun codeAt(items: Array<Code>, index: Int): Code? {
    return items.getOrNull(index)
}
fun requireNumber(value: Code): Unit {
    when (value) {
        is Code.Number -> if (value.value != 41) { error("enum payload") }
        Code.None -> error("wrong enum case")
    }
}
fun requireNone(value: Code): Unit {
    when (value) {
        Code.None -> {}
        is Code.Number -> error("wrong enum first case")
    }
}
fun main(): Unit {
    val items = arrayOf(Code.None, Code.Number(41))
    val hit = codeAt(items, 1)
    if (hit == null) { error("enum hit") }
    requireNumber(hit)
    val zeroTag = codeAt(items, 0)
    if (zeroTag == null) { error("missing enum first case") }
    requireNone(zeroTag)
    if (codeAt(items, -1) != null || codeAt(items, 2) != null) { error("enum miss") }
    println("enum bounds")
}
"#,
        b"enum bounds\n",
    );
}

#[test]
fn container_get_or_null_preserves_integer_ranges_with_and_without_map_results() {
    assert_both_native_entries(
        r#"
fun inlineRanges(): Unit {
    val values = listOf(6L..8L)
    val hit = values.getOrNull(0)
    val miss = values.getOrNull(1)
    if (hit == null) { error("inline range missing") }
    if (miss != null) { error("inline range out of bounds") }
    if (7L !in hit) { error("inline range payload") }
    if (9L in hit) { error("inline range upper bound") }
}
fun mappedRanges(): Unit {
    var table = mutableMapOf<Int, IntRange>()
    table.put(0, 1..3)
    val mapped = table[0]
    val list = listOf(10..<12)
    val hit = list.getOrNull(0)
    val miss = list.getOrNull(-1)
    if (mapped == null) { error("map range missing") }
    if (hit == null) { error("shared range missing") }
    if (miss != null) { error("shared range out of bounds") }
    if (11 !in hit) { error("shared range payload") }
    if (12 in hit) { error("shared range upper bound") }
}
fun main(): Unit {
    inlineRanges()
    mappedRanges()
    println("range results")
}
"#,
        b"range results\n",
    );
}

#[test]
fn container_get_or_null_plans_ranges_before_signatures_and_joins() {
    assert_both_native_entries(
        r#"
fun find(miss: Boolean): LongRange? {
    val values = listOf(6L..8L)
    val result: LongRange? = if (miss) null else values.getOrNull(0)
    return result
}
fun main(): Unit {
    val miss = find(true)
    val hit = find(false)
    if (miss != null) { error("unexpected range") }
    if (hit == null) { error("missing range") }
    if (7L !in hit) { error("wrong range") }
    println("range return")
}
"#,
        b"range return\n",
    );
}

#[test]
fn container_get_or_null_elvis_preserves_copyable_aggregates_and_lazy_fallback() {
    assert_both_native_entries(
        r#"
value class Point(val x: Int, val y: Boolean)
enum class Code { Empty, Number(value: Int) }

fun fallbackPoint(): Point { println("fallback point"); return Point(-1, false) }
fun fallbackCode(): Code { println("fallback code"); return Code.Number(7) }
fun fallbackRange(): LongRange { println("fallback range"); return 0L..1L }

fun pointAt(items: List<Point?>, index: Int): Point = items.getOrNull(index) ?: fallbackPoint()
fun codeAt(items: Array<Code>, index: Int): Code = (items.getOrNull(index)) ?: fallbackCode()
fun rangeAt(items: MutableList<LongRange>, index: Int): LongRange =
    items.getOrNull(index) ?: fallbackRange()
fun makePoints(): List<Point> {
    println("receiver point")
    return listOf(Point(10, false))
}
fun leaveFromIndex(): Point {
    return makePoints().getOrNull(return Point(42, false)) ?: fallbackPoint()
}

fun main(): Unit {
    val points = listOf<Point?>(null, Point(0, false), Point(42, true))
    val zero = pointAt(points, 1)
    val hit = pointAt(points, 2)
    val absent = pointAt(points, 0)
    val missing = pointAt(points, 3)
    if (zero.x != 0 || zero.y || hit.x != 42 || !hit.y || absent.x != -1 || missing.x != -1) {
        error("wrong point")
    }

    val codes = arrayOf(Code.Empty, Code.Number(41))
    val first = codeAt(codes, 0)
    when (first) {
        Code.Empty -> println("zero tag")
        is Code.Number -> error("wrong tag")
    }
    val number = codeAt(codes, 1)
    when (number) {
        Code.Empty -> error("wrong number tag")
        is Code.Number -> if (number.value != 41) { error("wrong number") }
    }
    val last = codeAt(codes, -1)
    when (last) {
        Code.Empty -> error("wrong fallback")
        is Code.Number -> if (last.value != 7) { error("wrong fallback payload") }
    }

    val ranges = mutableListOf(7L..9L)
    val range = rangeAt(ranges, 0)
    val fallback = rangeAt(ranges, 4)
    if (8L !in range || 1L !in fallback || 8L in fallback) { error("wrong range") }
    val early = leaveFromIndex()
    if (early.x != 42 || early.y) { error("wrong early return") }
    println("aggregate joins")
}
"#,
        b"fallback point\nfallback point\nzero tag\nfallback code\nfallback range\nreceiver point\naggregate joins\n",
    );
}
