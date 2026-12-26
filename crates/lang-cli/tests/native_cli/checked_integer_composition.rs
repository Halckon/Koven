//! SPEC-0817 and SPEC-0819 through both nullable integer representations.
use super::assert_both_native_entries;

#[test]
fn checked_integer_composition_compares_success_and_both_failure_edges() {
    for map_setup in [
        "",
        r#"    var numbers = mutableMapOf<Int, Int>()
    numbers.put(1, 42)
    if (numbers.get(1) != 42) { error("Map lookup") }
"#,
    ] {
        let source = [
            r#"fun combine(value: Long, delta: Int): Int? {
    val number = value.toIntOrNull()
    if (number != null) {
        return number.checkedPlus(delta)
    }
    return null
}

fun main(): Unit {
"#,
            map_setup,
            r#"    val answer = combine(40L, 2)
    if (answer == null) { error("missing sum") }
    if (answer != 42) { error("incorrect sum") }
    println("answer")
    val maximum = combine(2147483647L, 0)
    if (maximum == null) { error("maximum should convert") }
    if (maximum != 2147483647) { error("incorrect maximum") }
    val failedConversion = combine(4294967296L, 0)
    val failedAddition = combine(2147483647L, 1)
    if (failedConversion != null) { error("conversion should fail") }
    if (failedAddition != null) { error("addition should fail") }
    println("both failures preserved")
}
"#,
        ]
        .concat();
        assert_both_native_entries(&source, b"answer\nboth failures preserved\n");
    }
}

#[test]
fn checked_integer_composition_preserves_structural_lookup_and_result_cleanup() {
    assert_both_native_entries(
        r#"
value class ThresholdKey(val id: Long, val tag: Int)

class Scope {
    deinit() { println("drop") }
}

fun compute(table: Map<ThresholdKey, Long>, key: ThresholdKey): Result<Int, String> {
    val found = table[key]
    if (found == null) { return Err("missing".clone()) }
    val narrowed = found.toIntOrNull()
    if (narrowed == null) { return Err("range".clone()) }
    val incremented = narrowed.checkedPlus(1)
    if (incremented == null) { return Err("overflow".clone()) }
    return Ok(incremented)
}

fun read(table: Map<ThresholdKey, Long>, key: ThresholdKey): Result<Int, String> {
    val scope = Scope()
    val count = compute(table, key)?
    return Ok(count)
}

fun report(table: Map<ThresholdKey, Long>, key: ThresholdKey): Unit {
    val result = read(table, key)
    when (result) {
        is Ok -> {
            if (result.success != 42) { error("wrong sum") }
            println("42")
        }
        is Err -> println(result.error)
    }
}

fun main(): Unit {
    val hit = ThresholdKey(4294967297L, 3)
    val outside = ThresholdKey(8589934593L, 3)
    val max = ThresholdKey(12884901889L, 3)
    val absent = ThresholdKey(17179869185L, 3)
    var source = mutableMapOf<ThresholdKey, Long>()
    source.put(hit, 41L)
    source.put(outside, 2147483648L)
    source.put(max, 2147483647L)
    val table = source.consume()
    report(table, hit)
    report(table, outside)
    report(table, max)
    report(table, absent)
    if (table[hit] != 41L || table.contains(absent)) { error("map must survive") }
}
"#,
        b"drop\n42\ndrop\nrange\ndrop\noverflow\ndrop\nmissing\n",
    );
}

#[test]
fn l20_fallbacks_support_signed_literals_in_if_and_when_on_both_entries() {
    assert_both_native_entries(
        r#"
fun lookupOrWhen(xs: List<Int>, i: Int): Int = xs.getOrNull(i) ?: when (i) {
    -1 -> 99
    else -> 0
}

fun divOrIf(a: Int, b: Int, flag: Boolean): Int = a.checkedDiv(b) ?: if (flag) -1 else -2

fun divOrWhen(a: Int, b: Int): Int = a.checkedDiv(b) ?: when (b) {
    0 -> -1
    else -> -2
}

fun convertOrIf(x: Long, flag: Boolean): Int = x.toIntOrNull() ?: if (flag) -1 else -2

fun convertOrWhen(x: Long): Int = x.toIntOrNull() ?: when (x) {
    0L -> 0
    else -> -9
}

fun main(): Unit {
    val xs = listOf(10, 20)
    println("${lookupOrWhen(xs, 1)} ${lookupOrWhen(xs, -1)} ${lookupOrWhen(xs, 5)}")
    println("${divOrIf(10, 2, true)} ${divOrIf(10, 0, true)} ${divOrIf(10, 0, false)}")
    println("${divOrWhen(10, 2)} ${divOrWhen(10, 0)}")
    println("${convertOrIf(42L, true)} ${convertOrIf(99999999999L, true)} ${convertOrIf(99999999999L, false)}")
    println("${convertOrWhen(42L)} ${convertOrWhen(99999999999L)}")
}
"#,
        b"20 99 0
5 -1 -2
5 -1
42 -1 -2
42 -9
",
    );
}

#[test]
fn l20_nested_elvis_supports_scalar_expression_operands_on_both_entries() {
    assert_both_native_entries(
        r#"
fun checkedArg(a: Int, b: Int, c: Int): Int =
    a.checkedPlus(b) ?: a.checkedMinus(c + 1) ?: -99

fun checkedRecv(a: Int, b: Int, c: Int): Int =
    a.checkedPlus(b) ?: (a + 1).checkedMinus(c) ?: -99

fun lookupExprIdx(xs: List<Int>, i: Int, j: Int): Int =
    xs.getOrNull(i) ?: xs.getOrNull(j + 1) ?: -1

fun convertExprRecv(x: Long, y: Long): Int =
    x.toIntOrNull() ?: (y + 1L).toIntOrNull() ?: -1

fun checkedThenLookup(xs: List<Int>, a: Int, b: Int, i: Int): Int =
    a.checkedPlus(b) ?: xs.getOrNull(i + 1) ?: -1

fun convertByteExpr(x: Int, y: Int): Byte =
    x.toByteOrNull() ?: (y + 1).toByteOrNull() ?: 0.toByte()

fun main(): Unit {
    val xs = listOf(10, 20)
    println("${checkedArg(2147483647, 1, 5)} ${checkedArg(3, 4, 5)}")
    println("${checkedRecv(10, 2, 5)} ${checkedRecv(10, 2147483647, 5)}")
    println("${lookupExprIdx(xs, 5, 0)} ${lookupExprIdx(xs, 5, 5)}")
    println("${convertExprRecv(999999999999L, 41L)} ${convertExprRecv(7L, 41L)}")
    println("${checkedThenLookup(xs, 2147483647, 1, 0)}")
    println("${convertByteExpr(999, 41)}")
}
"#,
        b"2147483641 7
12 6
20 -1
42 7
20
42
",
    );
}

#[test]
fn l20_nested_elvis_supports_diverging_rhs_on_both_entries() {
    assert_both_native_entries(
        r#"
fun checkedReturn(a: Int, b: Int, c: Int): Int =
    a.checkedPlus(b) ?: a.checkedMinus(c + 1) ?: return -99

fun checkedThreeDeepReturn(a: Int, b: Int, c: Int, d: Int): Int =
    a.checkedPlus(b) ?: a.checkedMinus(c + 1) ?: b.checkedTimes(d) ?: return -77

fun lookupReturn(xs: List<Int>, i: Int, j: Int): Int =
    xs.getOrNull(i) ?: xs.getOrNull(j + 1) ?: return -1

fun convertReturn(x: Long, y: Long): Int =
    x.toIntOrNull() ?: (y + 1L).toIntOrNull() ?: return -5

fun loopBreak(xs: List<Int>): Int {
    var total = 0
    var i = 0
    while (i < 5) {
        val v = xs.getOrNull(i) ?: xs.getOrNull(i + 1) ?: break
        total = total + v
        i = i + 1
    }
    return total
}

fun main(): Unit {
    val xs = listOf(10, 20)
    println("${checkedReturn(2147483647, 1, 5)} ${checkedReturn(-2147483648, -1, 5)} ${checkedReturn(3, 4, 5)}")
    println("${checkedThreeDeepReturn(-2147483648, -2, 5, 3)} ${checkedThreeDeepReturn(-2147483648, -2, 5, 2000000000)}")
    println("${lookupReturn(xs, 5, 0)} ${lookupReturn(xs, 5, 5)}")
    println("${convertReturn(999999999999L, 41L)} ${convertReturn(999999999999L, 999999999999L)}")
    println("${loopBreak(xs)}")
}
"#,
        b"2147483641 -99 7
-6 -77
20 -1
42 -5
30
",
    );
}

/// SPEC-1285: a failed nested scalar Elvis continues the actual loop rather
/// than exiting it; later inner and outer hits still execute the common tail.
#[test]
fn l20_nested_elvis_continue_skips_only_missed_rounds_on_both_entries() {
    assert_both_native_entries(
        r#"
fun loopContinue(xs: List<Int>): Unit {
    var total = 0
    var hits = 0
    var i = -3
    while (i < 2) {
        i = i + 1
        val v = xs.getOrNull(i) ?: xs.getOrNull(i + 1) ?: continue
        total = total + v
        hits = hits + 1
    }
    println("${total} ${hits}")
}

fun main(): Unit {
    val xs = listOf(10, 20)
    loopContinue(xs)
}
"#,
        b"40 3\n",
    );
}

/// SC-01 / SPEC-1285: recoverable conversions and the actual loop continue
/// share the lexical resource-exit contract; a present zero does not fall back.
#[test]
fn nested_conversion_elvis_continue_retires_one_resource_per_round_on_both_entries() {
    assert_both_native_entries(
        r#"
class Guard(val id: Int) { deinit() { println("drop ${this.id}") } }

fun primary(step: Int): Long {
    println("primary ${step}")
    return if (step == 0) 0L else if (step == 3) 9L else 5000000000L
}

fun secondary(step: Int): Long {
    println("secondary ${step}")
    return if (step == 1) 7L else 5000000000L
}

fun main(): Unit {
    var i = 0
    var total = 0
    while (i < 4) {
        val step = i
        val guard = Guard(step)
        i = i + 1
        val value = primary(step).toIntOrNull() ?: secondary(step).toIntOrNull() ?: continue
        println("hit ${guard.id}:${value}")
        total = total + value
    }
    println("sum ${total}")
}
"#,
        b"primary 0\nhit 0:0\ndrop 0\nprimary 1\nsecondary 1\nhit 1:7\ndrop 1\nprimary 2\nsecondary 2\ndrop 2\nprimary 3\nhit 3:9\ndrop 3\nsum 16\n",
    );
}
