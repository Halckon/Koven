use std::fmt::Write;

use super::assert_both_native_entries;

#[test]
fn public_map_accepts_all_integer_key_types() {
    let cases = [
        ("Byte", "(-128).toByte()", "127.toByte()", "0.toByte()"),
        (
            "Short",
            "(-32768).toShort()",
            "32767.toShort()",
            "0.toShort()",
        ),
        ("Int", "-2147483648", "2147483647", "0"),
        ("Long", "1L", "4294967297L", "-9223372036854775808L"),
        ("UByte", "0u.toUByte()", "255u.toUByte()", "1u.toUByte()"),
        (
            "UShort",
            "0u.toUShort()",
            "65535u.toUShort()",
            "1u.toUShort()",
        ),
        ("UInt", "0u", "4294967295u", "1u"),
        ("ULong", "1uL", "4294967297uL", "18446744073709551615uL"),
    ];
    let template = r#"
fun updateKeyType(first: KeyType, second: KeyType, absent: KeyType): Unit {
    var table: MutableMap<KeyType, Int> = mutableMapOf<KeyType, Int>()
    table.put(first, 11)
    table[second] = 22
    if (table.size != 2 || table.contains(absent)) { error("KeyType insertion") }
    if (table[first] != 11 || table.get(second) != 22) { error("KeyType lookup") }
    table.put(first, 33)
    if (table.size != 2 || table.get(first) != 33) { error("KeyType replacement") }
    if (table.remove(second) != 22 || table.contains(second)) { error("KeyType remove") }
    val fixed: Map<KeyType, Int> = table.consume()
    if (fixed[first] != 33 || fixed.get(absent) != null) { error("KeyType read-only lookup") }
    val empty = mapOf<KeyType, Int>()
    if (empty.contains(first)) { error("KeyType empty map") }
}
"#;
    let mut source = String::new();
    let mut main = String::from("fun main(): Unit {\n");
    for (key, first, second, absent) in cases {
        source.push_str(&template.replace("KeyType", key));
        writeln!(main, "    update{key}({first}, {second}, {absent})").unwrap();
    }
    main.push_str("    println(\"integer map keys\")\n}\n");
    source.push_str(&main);

    assert_both_native_entries(&source, b"integer map keys\n");
}

#[test]
fn public_map_retains_full_ulong_keys_across_growth() {
    assert_both_native_entries(
        r#"
fun key(index: Int, mirrored: Boolean): ULong {
    val wide = index.toULong()
    val low = if (mirrored) wide else 1uL
    return (wide shl 32uL) or low
}

fun grow(mirrored: Boolean): Unit {
    var table = mutableMapOf<ULong, Int>()
    var next = 0
    while (next < 60) {
        val entry = key(next, mirrored)
        table.put(entry, next)
        next = next + 1
    }
    if (table.size != 60) { error("high words must identify separate keys") }
    var expected = 0
    while (expected < 60) {
        val entry = key(expected, mirrored)
        if (table.get(entry) != expected) { error("key lost during rehash") }
        expected = expected + 1
    }
}

fun main(): Unit {
    grow(false)
    grow(true)
    println("wide map growth")
}
"#,
        b"wide map growth\n",
    );
}

#[test]
fn integer_range_map_keys_follow_sequence_equality() {
    assert_both_native_entries(
        r#"fun intKeys(): Unit {
    var entries: MutableMap<IntRange, Int> = mutableMapOf<IntRange, Int>()
    entries.put(1..3, 11)
    if (entries.get(1..<4) != 11 || entries.contains(2..3) || entries.contains(1..4)) {
        error("nonempty Int range key")
    }
    entries.put((-7)..(-8), 12)
    entries.put(0..<0, 13)
    entries.put(0..0, 14)
    if (entries.size != 3 || entries.get(45..<(-10)) != 13 || entries.get(0..0) != 14) {
        error("empty Int ranges must share a key distinguished from a singleton")
    }
    if (entries.remove(9..1) != 13 || (0..<0) in entries || entries.get(0..0) != 14) {
        error("removing an equivalent Int key")
    }
    val frozen = entries.consume()
    if ((1..<4) !in frozen) { error("immutable Int range lookup") }
}

fun longKeys(): Unit {
    var entries: MutableMap<LongRange, Int> = mutableMapOf<LongRange, Int>()
    val lowest = -9223372036854775808L
    val highest = 9223372036854775807L
    entries.put(lowest..highest, 41)
    entries.put(highest..highest, 42)
    entries.put(lowest..<lowest, 43)
    var first: Long = 0L
    while (first < 48L) {
        val high = 4294967296L + first
        entries.put(high..(high + 1L), first.toInt())
        first = first + 1L
    }
    if (entries.size != 51 || entries.get(lowest..highest) != 41 || entries.get(highest..highest) != 42) {
        error("Long extrema after growth")
    }
    if (entries.contains(lowest..lowest) || entries.contains(1L..2L)) {
        error("distinct Long bounds")
    }
    if (entries.get(highest..<lowest) != 43 || entries.remove(highest..lowest) != 43) {
        error("empty Long range during rehash")
    }
    if (entries.get(4294967297L..<4294967299L) != 1 || entries.contains(highest..<lowest)) {
        error("Long sequence keys")
    }
}

fun main(): Unit {
    intKeys()
    longKeys()
    println("integer range map keys")
}
"#,
        b"integer range map keys\n",
    );
}

#[test]
fn integer_range_fields_preserve_map_insertion_order() {
    assert_both_native_entries(
        r#"value class Window(val lane: Int, val bounds: IntRange)

fun main(): Unit {
    var entries: MutableMap<Window, Int> = mutableMapOf()
    entries.put(Window(12, 9..(-1)), 91)
    entries.put(Window(13, 3..1), 92)
    entries.put(Window(12, 3..5), 93)

    var index = 0
    while (index < 48) {
        val first = 10 + index * 4
        entries[Window(12, first..(first + 1))] = 1000 + index
        index = index + 1
    }

    entries.put(Window(12, (-7)..<(-7)), 101)
    entries.put(Window(12, 3..<6), 103)
    if (entries.size != 51 || entries.get(Window(12, 70..(-70))) != 101 ||
        entries.get(Window(13, 70..(-70))) != 92) {
        error("compare Range and sibling fields")
    }

    if (entries.remove(Window(13, 99..<99)) != 92) { error("remove equivalent nested key") }
    entries.put(Window(13, 120..(-6)), 102)

    val ordered: Map<Window, Int> = entries.consume()
    var position = 0
    for ((key, value) in ordered) {
        val expected = when (position) {
            0 -> 101
            1 -> 103
            50 -> 102
            else -> 1000 + position - 2
        }
        if (value != expected) { error("nested key insertion order") }
        position = position + 1
    }
    if (position != 51) { error("nested key iteration length") }
    println("nested range key order")
}
"#,
        b"nested range key order\n",
    );
}

#[test]
fn nullable_int_map_keys_inline_presence_retains_null_and_zero() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val missing: Int? = null
    val zero: Int? = 0
    var table = mutableMapOf<Int?, Int>()
    table.put(missing, 11)
    table.put(zero, 22)
    table.put(missing, 33)
    if (table.size != 2 || !table.contains(missing) || !table.contains(zero)) {
        error("inline nullable key occupancy")
    }
    println("inline nullable keys")
}
"#,
        b"inline nullable keys\n",
    );
}

#[test]
fn nullable_int_map_keys_registered_presence_survives_query_growth_remove() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val missing: Int? = null
    val zero: Int? = 0
    var table = mutableMapOf<Int?, Int>()
    table.put(missing, 11)
    table.put(zero, 22)
    table.put(missing, 33)
    if (table.size != 2 || table.get(missing) != 33 || table.get(zero) != 22) {
        error("registered nullable keys")
    }
    var n = 1
    while (n <= 60) {
        val k: Int? = n
        table.put(k, n)
        n = n + 1
    }
    if (table.size != 62 || table.get(missing) != 33 || table.get(zero) != 22) {
        error("nullable key growth")
    }
    var expected = 1
    while (expected <= 60) {
        val k: Int? = expected
        if (table.get(k) != expected) { error("nullable key lost") }
        expected = expected + 1
    }
    if (table.remove(missing) != 33 || table.contains(missing) || table.get(zero) != 22) {
        error("nullable key removal")
    }
    val frozen = table.consume()
    if (frozen.contains(missing) || frozen.get(zero) != 22) { error("frozen nullable keys") }
    val empty = mapOf<Int?, Int>()
    if (empty.contains(missing)) { error("empty nullable keys") }
    println("registered nullable keys")
}
"#,
        b"registered nullable keys\n",
    );
}

// These probes compare the same nullable key domain and actual receivers.
// Membership alone must distinguish an occupied null key from a miss, and
// inserting null and zero must create separate keys (size == 2).
const NULLABLE_MAP_SELECTOR_TABLE: &str = r#"
fun selectorMap(): MutableMap<Int?, Int> {
    println("map")
    val nullKey: Int? = null
    val zero: Int? = 0
    var table = mutableMapOf<Int?, Int>()
    table.put(nullKey, 11)
    table.put(zero, 22)
    if (table.size != 2) { error("nullable key identity") }
    return table
}
"#;

fn assert_nullable_map_selector_membership(selectors: &str) {
    let entry = r#"
fun main(): Unit {
    val nullKey: Int? = null
    val zero: Int? = 0
    val absent: Int? = 7
    if (positive(nullKey)) { println("in null") } else { error("stored null must hit") }
    if (positive(zero)) { println("in zero") } else { error("stored zero must hit") }
    if (!positive(absent)) { println("in absent") } else { error("absent value must miss") }
    if (!negative(nullKey)) { println("!in null") } else { error("negated null hit") }
    if (!negative(zero)) { println("!in zero") } else { error("negated zero hit") }
    if (negative(absent)) { println("!in absent") } else { error("negated absent miss") }
}
"#;
    assert_both_native_entries(
        &format!("{NULLABLE_MAP_SELECTOR_TABLE}{selectors}{entry}"),
        b"map\nin null\nmap\nin zero\nmap\nin absent\nmap\n!in null\nmap\n!in zero\nmap\n!in absent\n",
    );
}

#[test]
fn nullable_int_map_binary_membership_is_selector_control() {
    assert_nullable_map_selector_membership(
        r#"
fun positive(key: Int?): Boolean = key in selectorMap()
fun negative(key: Int?): Boolean = key !in selectorMap()
"#,
    );
}

#[test]
fn nullable_int_map_when_membership_matches_binary_control() {
    assert_nullable_map_selector_membership(
        r#"
fun positive(key: Int?): Boolean = when (key) {
    in selectorMap() -> true
    else -> false
}
fun negative(key: Int?): Boolean = when (key) {
    !in selectorMap() -> true
    else -> false
}
"#,
    );
}

#[test]
fn nullable_int_map_when_earlier_null_match_skips_receiver() {
    // Distinct from the simple membership control above: a literal null arm
    // matches before reaching the receiver. On other paths the Map is
    // evaluated exactly once and its original occupancy checks still apply.
    assert_both_native_entries(
        &format!(
            "{NULLABLE_MAP_SELECTOR_TABLE}{}",
            r#"
fun select(key: Int?): Boolean = when (key) {
    null -> true
    in selectorMap() -> true
    else -> false
}
fun main(): Unit {
    val nullKey: Int? = null
    val zero: Int? = 0
    val absent: Int? = 7
    if (select(nullKey)) { println("early null") } else { error("null arm missed") }
    if (select(zero)) { println("zero hit") } else { error("stored zero must hit") }
    if (!select(absent)) { println("absent miss") } else { error("absent value must miss") }
}
"#,
        ),
        b"early null\nmap\nzero hit\nmap\nabsent miss\n",
    );
}

#[test]
fn nonnullable_int_operands_lift_to_inline_nullable_map_keys() {
    assert_both_native_entries(
        r#"
fun key(n: Int): Int { println("key"); return n }
fun table(): MutableMap<Int?, Int> {
    println("table")
    var m = mutableMapOf<Int?, Int>()
    val absent: Int? = null
    m.put(absent, 11)
    m.put(0, 22)
    return m
}
fun main(): Unit {
    if (!(key(0) in table())) { error("hit") }
    if (!(key(7) !in table())) { error("miss") }
    if (!table().contains(key(0))) { error("method hit") }
    val m = table()
    val n: Int? = null
    val z: Int? = 0
    if (m.size != 2 || !m.contains(n) || !m.contains(z) || !m.contains(0)) { error("null vs zero") }
    println("inline lift")
}
"#,
        b"key\ntable\nkey\ntable\ntable\nkey\ntable\ninline lift\n",
    );
}

#[test]
fn nonnullable_int_operands_lift_to_registered_nullable_map_keys() {
    assert_both_native_entries(
        r#"
fun key(n: Int): Int { println("key"); return n }
fun value(n: Int): Int { println("value"); return n }
fun borrowedProbe(k: Int, m: Map<Int?, Int>): Boolean = k in m
fun main(): Unit {
    val absent: Int? = null
    val zero: Int? = 0
    var m = mutableMapOf<Int?, Int>()
    m.put(absent, 11)
    m.put(key(0), value(22))
    m[key(1)] = value(33)
    m.put(0, 44)
    if (m.size != 3 || m.get(absent) != 11 || m.get(zero) != 44 || m[0] != 44 || m.get(1) != 33) {
        error("registered nullable lift")
    }
    if (!(0 in m) || 7 in m || !(7 !in m) || !m.contains(0)) { error("membership lift") }
    if (m.remove(1) != 33 || m.contains(1) || m.remove(7) != null) { error("remove lift") }
    val frozen = m.consume()
    if (frozen[0] != 44 || frozen.get(absent) != 11 || frozen.contains(1) || !borrowedProbe(0, frozen)) { error("frozen lift") }
    println("registered lift")
}
"#,
        b"key\nvalue\nkey\nvalue\nregistered lift\n",
    );
}

#[test]
fn nonnullable_int_operands_lift_before_map_key_borrow() {
    assert_both_native_entries(
        r#"
fun visit(key: Int, m: Map<Int?, String>): Unit {
    block {
        borrow val item = m.requireValue(key)
        println(item)
    }
    if (!m.withValue(key, { item -> println(item) })) { error("missing") }
    if (m.withValue(7, { item -> error("unexpected item") })) { error("unexpected hit") }
    println("${key}")
}
fun main(): Unit {
    var m = mutableMapOf<Int?, String>()
    val absent: Int? = null
    m.put(absent, "null")
    m.put(0, "zero")
    val fixed = m.consume()
    visit(0, fixed)
}
"#,
        b"zero\nzero\n0\n",
    );
}
