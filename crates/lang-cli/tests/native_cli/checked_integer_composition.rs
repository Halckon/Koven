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
