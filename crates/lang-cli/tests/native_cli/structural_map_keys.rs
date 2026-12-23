use super::assert_both_native_entries;

#[test]
fn closed_generic_enum_keys_replay_the_original_map_source() {
    assert_both_native_entries(
        include_str!("../fixtures/generic-enum-map-key/main.ko"),
        b"generic enum keys\n",
    );
}

#[test]
fn closed_generic_enum_keys_use_distinct_concrete_payload_layouts() {
    assert_both_native_entries(
        r#"
enum class Key<T> { Found(value: T), Fixed(marker: Char), Empty }
fun wide(value: Long): Key<Long> = Key.Found(value)
fun bit(value: Boolean): Key<Boolean> = Key.Found(value)
fun flagMarker(): Key<Boolean> = Key.Fixed('界')

fun main(): Unit {
    var numbers = mutableMapOf<Key<Long>, Int>()
    numbers.put(wide(4294967336L), 19)
    numbers.put(wide(40L), 29)
    if (numbers.size != 2 || numbers.get(wide(4294967336L)) != 19 ||
        numbers.get(wide(40L)) != 29) { error("wide payload") }

    var flags = mutableMapOf<Key<Boolean>, Int>()
    flags.put(bit(true), 39)
    flags.put(bit(false), 49)
    flags.put(flagMarker(), 59)
    if (flags.size != 3 || flags.get(bit(true)) != 39 ||
        flags.get(bit(false)) != 49 || flags.get(flagMarker()) != 59) { error("flag payload") }
    println("enum key layouts")
}
"#,
        b"enum key layouts\n",
    );
}

#[test]
fn non_generic_copyable_keys_use_closed_generic_value_fields() {
    assert_both_native_entries(
        include_str!("../fixtures/l1-composed-map-key/main.ko"),
        b"composite map keys\n",
    );
}

#[test]
fn non_generic_move_only_keys_use_closed_generic_value_fields() {
    assert_both_native_entries(
        include_str!("../fixtures/l1-composed-map-key/owned_outer.ko"),
        b"owned composite map keys\n",
    );
}

#[test]
fn concrete_generic_value_keys_use_each_instantiated_field_layout() {
    assert_both_native_entries(
        r#"
value class Key<T>(val item: T)
value class Fixed<Unused>(val key: Key<Long>, val tag: Int)

fun main(): Unit {
    var narrow = mutableMapOf<Key<Int>, Int>()
    narrow.put(Key<Int>(2), 9)
    if ((narrow.get(Key<Int>(2)) ?: -1) != 9) { error("lookup") }
    narrow.put(Key<Int>(2), 19)
    if (narrow.size != 1 || narrow.get(Key<Int>(2)) != 19 || narrow.contains(Key<Int>(3))) {
        error("independent equal keys replace the value")
    }

    var wide = mutableMapOf<Key<Long>, Int>()
    wide.put(Key<Long>(4294967336L), 29)
    wide.put(Key<Long>(40L), 39)
    if (wide.size != 2 || wide.get(Key<Long>(4294967336L)) != 29 || wide.get(Key<Long>(40L)) != 39) {
        error("upper field bits distinguish keys")
    }

    var fixed = mutableMapOf<Fixed<Int?>, Int>()
    fixed.put(Fixed<Int?>(Key<Long>(4294967336L), 2), 49)
    if (fixed.get(Fixed<Int?>(Key<Long>(4294967336L), 2)) != 49 ||
        fixed.contains(Fixed<Int?>(Key<Long>(40L), 2)) ||
        fixed.contains(Fixed<Int?>(Key<Long>(4294967336L), 3))) {
        error("the fixed nested field and the tag identify the key")
    }
    println("generic map keys")
}
"#,
        b"generic map keys\n",
    );
}

#[test]
fn copied_value_keys_survive_growth_replacement_and_removal() {
    assert_both_native_entries(
        r#"
value class Region(val band: Boolean, val high: Long)
value class EntryKey(val region: Region, val lane: Int)

fun read(table: Map<EntryKey, Int>, key: EntryKey): Int? = table[key]

fun entry(index: Int, band: Boolean, lane: Int): EntryKey =
    EntryKey(Region(band, (index.toLong() shl 32L) or 1L), lane)

fun main(): Unit {
    var table: MutableMap<EntryKey, Int> = mutableMapOf()
    var index = 0
    while (index < 48) {
        table.put(entry(index, true, 7), index)
        index = index + 1
    }
    val first = entry(3, true, 7)
    val same = EntryKey(Region(true, 12884901889L), 7)
    val otherBand = entry(3, false, 7)
    // Lane 91 has the same starting bucket as lane 7 at capacity 128.
    val otherLane = entry(3, true, 91)
    if (!table.contains(same) || table.get(same) != 3) { error("independent equal key") }
    if (table.contains(otherBand) || table.contains(otherLane)) { error("every field identifies the key") }
    table[same] = 103
    if (table.size != 48 || table[first] != 103) { error("replace equal key") }
    if (table.remove(same) != 103 || table.contains(first)) { error("remove equal key") }
    table.put(first, 203)
    if (table.size != 48 || table.get(same) != 203) { error("reuse removed key") }
    val fixed: Map<EntryKey, Int> = table.consume()
    index = 0
    while (index < 48) {
        val expected = if (index == 3) 203 else index
        if (read(fixed, entry(index, true, 7)) != expected) { error("key lost during growth") }
        index = index + 1
    }
    val empty = mapOf<EntryKey, Int>()
    if (empty.contains(first)) { error("empty map") }
    println("structural map keys")
}
"#,
        b"structural map keys\n",
    );
}

#[test]
fn string_fields_use_byte_equality_and_borrow_the_query_key() {
    assert_both_native_entries(
        r#"
value class MetricKey(val region: String, val tier: Int)

fun read(table: Map<MetricKey, Int>, key: MetricKey): Int? = table[key]

fun main(): Unit {
    var counters: MutableMap<MetricKey, Int> = mutableMapOf()
    val original = MetricKey("北\0部".clone(), 3)
    counters[original] = 10
    val borrowed = MetricKey("北\0部".clone(), 3)
    val prefix = MetricKey("北".clone(), 3)
    // Both strings start at the same bucket before growth.
    val otherBytes = MetricKey("北\0间".clone(), 3)
    val otherTier = MetricKey("北\0部".clone(), 4)
    if (counters.get(borrowed) != 10 || !counters.contains(borrowed)) { error("byte equality") }
    if (counters.contains(prefix) || counters.contains(otherBytes) || counters.contains(otherTier)) {
        error("every byte and tier participates")
    }

    var index = 0
    while (index < 32) {
        counters.put(MetricKey("eu".clone(), index), index)
        index = index + 1
    }
    if (counters.get(borrowed) != 10 || counters.size != 33) { error("grow string keys") }
    counters.put(MetricKey("北\0部".clone(), 3), 20)
    if (counters.size != 33 || counters[borrowed] != 20) { error("overwrite string key") }
    if (counters.remove(borrowed) != 20 || counters.contains(borrowed)) { error("remove string key") }
    counters.put(MetricKey("北\0部".clone(), 3), 30)
    val fixed = counters.consume()
    if (read(fixed, borrowed) != 30 || fixed.contains(prefix)) { error("borrow key reuse") }
    index = 0
    while (index < 32) {
        val probe = MetricKey("eu".clone(), index)
        if (read(fixed, probe) != index) { error("entry lost in rehash") }
        index = index + 1
    }
    println("string fields")
}
"#,
        b"string fields\n",
    );
}

#[test]
fn enum_map_keys_use_discriminant_and_recursively_hash_active_fields() {
    assert_both_native_entries(
        r#"
enum class Inner { Number(number: Long), Empty }
enum class Key { First(inner: Inner), Second(inner: Inner), Empty }

fun main(): Unit {
    var table = mutableMapOf<Key, Int>()
    var index = 0
    while (index < 29) {
        table.put(Key.First(Inner.Number(index.toLong())), index)
        index = index + 1
    }
    // During the cap-64 probe for Second(17), these fill the two preceding empty buckets.
    table.put(Key.First(Inner.Number(66L)), 66)
    table.put(Key.First(Inner.Number(42L)), 42)
    val start = Key.First(Inner.Number(0L))
    val end = Key.First(Inner.Number(28L))
    val otherTag = Key.Second(Inner.Number(17L))
    val otherInner = Key.First(Inner.Empty)
    // The probe must reach the First(17) slot with the same payload.
    if (start !in table || end !in table || otherTag in table || otherInner in table) { error("tag equality") }
    if (Key.First(Inner.Number(4294967296L)) in table) { error("high half") }
    table.put(otherTag, 50)
    table.put(Key.Empty, 60)
    table.put(otherTag, 51)
    if (table.get(otherTag) != 51 || table.remove(start) != 0 || start in table) { error("mutation") }
    val readonly = table.consume()
    if (readonly.get(otherTag) != 51 || readonly.get(Key.Empty) != 60 || readonly.get(end) != 28) { error("read only") }
    println("copy keys")
}
"#,
        b"copy keys\n",
    );
}

#[test]
fn enum_map_keys_borrow_and_release_string_payloads() {
    assert_both_native_entries(
        r#"
enum class Part { Text(text: String), Unset }
enum class Key { Name(part: Part, lane: Int), Alias(part: Part, lane: Int), Empty }

fun read(table: Map<Key, Int>, key: Key): Int? = table[key]

fun main(): Unit {
    var map = mutableMapOf<Key, Int>()
    map.put(Key.Name(Part.Text("北\0部".clone()), 3), 10)
    val key = Key.Name(Part.Text("北\0部".clone()), 3)
    val differentBytes = Key.Name(Part.Text("北\0间".clone()), 3)
    val differentCase = Key.Alias(Part.Text("北\0部".clone()), 3)
    val noText = Key.Name(Part.Unset, 3)
    if (key !in map || differentBytes in map || differentCase in map || noText in map) {
        error("active fields")
    }
    var index = 0
    while (index < 30) {
        map.put(Key.Name(Part.Text("eu".clone()), index), index)
        index = index + 1
    }
    map.put(Key.Name(Part.Text("北\0部".clone()), 3), 20)
    if (map.size != 31 || map.get(key) != 20 || map.remove(key) != 20 || key in map) {
        error("owning mutation")
    }
    map.put(Key.Name(Part.Text("北\0部".clone()), 3), 30)
    map.put(Key.Empty, 40)
    val fixed: Map<Key, Int> = map.consume()
    if (read(fixed, key) != 30 || fixed.get(Key.Empty) != 40 || differentCase in fixed) {
        error("readonly lookup")
    }
    index = 0
    while (index < 30) {
        val probe = Key.Name(Part.Text("eu".clone()), index)
        if (read(fixed, probe) != index) { error("grow string cases") }
        index = index + 1
    }
    println("owned keys")
}
"#,
        b"owned keys\n",
    );
}

#[test]
fn string_enum_map_keys_use_value_class_fields_and_borrow_for_lookup() {
    assert_both_native_entries(
        r#"
value class Part(val number: Long, val flag: Boolean, val interval: IntRange)
enum class Key { First(part: Part, marker: String), Alias(part: Part, marker: String), Bare(part: Part), Empty }

fun make(number: Long): Key =
    Key.First(Part(number, true, 1..2), "北\0部".clone())

fun read(table: Map<Key, Int>, key: Key): Int? = table[key]

fun main(): Unit {
    var table = mutableMapOf<Key, Int>()
    var index = 0
    while (index < 30) {
        table.put(make(index.toLong()), index)
        index = index + 1
    }
    table.put(make(4294967297L), 60)
    val query = Key.First(Part(4294967297L, true, 1..<3), "北\0部".clone())
    val otherCase = Key.Alias(Part(4294967297L, true, 1..2), "北\0部".clone())
    val otherFlag = Key.First(Part(4294967297L, false, 1..2), "北\0部".clone())
    val otherRange = Key.First(Part(4294967297L, true, 2..3), "北\0部".clone())
    val otherText = Key.First(Part(4294967297L, true, 1..2), "北\0间".clone())
    if (table[query] != 60 || table[make(1L)] != 1 || otherCase in table ||
        otherFlag in table || otherRange in table || otherText in table) { error("mixed equality") }
    table.put(make(4294967297L), 61)
    if (table.remove(query) != 61 || query in table) { error("mixed mutation") }
    table.put(make(4294967297L), 62)
    table.put(Key.Empty, 63)
    table.put(Key.Bare(Part(19L, false, 1..2)), 64)
    val fixed = table.consume()
    val bare = Key.Bare(Part(19L, false, 1..<3))
    if (read(fixed, query) != 62 || fixed.get(Key.Empty) != 63 ||
        fixed.get(make(29L)) != 29 || read(fixed, bare) != 64) {
        error("readonly mixed keys")
    }
    println("mixed keys")
}
"#,
        b"mixed keys\n",
    );
}

#[test]
fn copyable_enum_map_keys_hash_and_compare_value_class_payloads() {
    assert_both_native_entries(
        r#"
value class Part(val number: Long, val flag: Boolean)
enum class Key { First(part: Part), Second(part: Part), Empty }
fun main(): Unit {
    var keys = mutableMapOf<Key, Int>()
    keys.put(Key.First(Part(4294967297L, true)), 9)
    if (Key.First(Part(4294967297L, true)) !in keys) { error("not found") }
    if (Key.First(Part(1L, true)) in keys) { error("high bits") }
    if (Key.First(Part(4294967297L, false)) in keys) { error("flag") }
    if (Key.Second(Part(4294967297L, true)) in keys) { error("separate variant") }
    println("nested value fields")
}
"#,
        b"nested value fields\n",
    );
}

#[test]
fn copyable_enum_map_keys_use_range_equality_inside_value_class_payloads() {
    assert_both_native_entries(
        r#"
value class Window(val interval: IntRange, val number: Long)
enum class Key { Mark(window: Window), Empty }

fun read(table: Map<Key, Int>, key: Key): Int? = table[key]

fun main(): Unit {
    var table = mutableMapOf<Key, Int>()
    table.put(Key.Mark(Window(1..3, 4294967297L)), 7)
    val same = Key.Mark(Window(1..<4, 4294967297L))
    if (table.get(same) != 7 || Key.Mark(Window(1..3, 1L)) in table) {
        error("range or number")
    }
    table.put(Key.Mark(Window(9..<9, 0L)), 8)
    val emptyRange = Key.Mark(Window(5..<5, 0L))
    table.put(emptyRange, 9)
    if (table.size != 2 || table.remove(same) != 7 || same in table) { error("mutation") }
    table.put(Key.Empty, 10)
    val fixed = table.consume()
    if (read(fixed, Key.Mark(Window(9..<9, 0L))) != 9 || read(fixed, Key.Empty) != 10) {
        error("readonly range or tag")
    }
    println("nested range keys")
}
"#,
        b"nested range keys\n",
    );
}

#[test]
fn value_class_keys_compare_copyable_enum_tags_and_payloads_after_a_collision() {
    assert_both_native_entries(
        r#"
enum class Part { Number(value: Long), Alternate(value: Long), Empty }
value class Key(val part: Part)

fun main(): Unit {
    var table = mutableMapOf<Key, Int>()
    val wide = Key(Part.Number(4294967336L))
    val narrow = Key(Part.Number(40L))
    val alternate = Key(Part.Alternate(4294967336L))
    table.put(wide, 100)
    // Wide and narrow begin at bucket 12. Alternate starts at bucket 7.
    // Occupy buckets 7 through 11 so Alternate also compares against wide.
    table.put(Key(Part.Number(123L)), 1)
    table.put(Key(Part.Number(4L)), 2)
    table.put(Key(Part.Number(34L)), 3)
    table.put(Key(Part.Number(2L)), 4)
    table.put(Key(Part.Number(1L)), 5)
    if (narrow in table || alternate in table) { error("colliding keys must differ") }
    table.put(narrow, 200)
    table.put(alternate, 300)
    table.put(Key(Part.Empty), 400)
    table.put(Key(Part.Number(4294967336L)), 101)
    if (table.size != 9 || table[wide] != 101 || table[narrow] != 200 ||
        table[alternate] != 300 || table[Key(Part.Empty)] != 400) { error("separate keys") }
    if (table.remove(narrow) != 200 || narrow in table || wide !in table) { error("remove collision") }

    var index = 0
    while (index < 30) {
        table.put(Key(Part.Number(1000L + index.toLong())), index)
        index = index + 1
    }
    val fixed = table.consume()
    if (fixed[Key(Part.Number(4294967336L))] != 101 ||
        fixed[Key(Part.Alternate(4294967336L))] != 300 || fixed[Key(Part.Empty)] != 400 ||
        fixed[Key(Part.Number(1029L))] != 29) { error("structural keys after growth") }
    println("value class enum keys")
}
"#,
        b"value class enum keys\n",
    );
}

#[test]
fn concrete_generic_value_keys_with_string_payloads_work_on_both_entries() {
    assert_both_native_entries(
        r#"value class Wrap<T>(val value: T)
value class Outer(val key: Wrap<String>, val label: String)

fun main(): Unit {
    var table = mutableMapOf<Wrap<String>, Int>()
    table.put(Wrap("alpha".clone()), 10)
    table.put(Wrap("beta".clone()), 20)
    table.put(Wrap("alpha".clone()), 11)
    println("${table.get(Wrap("alpha".clone())) ?: -1} ${table.get(Wrap("beta".clone())) ?: -1} ${table.get(Wrap("gamma".clone())) ?: -1}")
    val removed = table.remove(Wrap("beta".clone()))
    println("${removed ?: -1} ${table.get(Wrap("beta".clone())) ?: -1}")

    var outer = mutableMapOf<Outer, Int>()
    outer.put(Outer(Wrap("k".clone()), "one".clone()), 7)
    outer.put(Outer(Wrap("k".clone()), "two".clone()), 8)
    println("${outer.get(Outer(Wrap("k".clone()), "one".clone())) ?: -1} ${outer.get(Outer(Wrap("k".clone()), "two".clone())) ?: -1}")
}
"#,
        b"11 20 -1\n20 -1\n7 8\n",
    );
}

#[test]
fn concrete_generic_enum_keys_with_string_payloads_work_on_both_entries() {
    assert_both_native_entries(
        r#"enum class Key<T> {
    Code(value: T),
    Empty
}

fun main(): Unit {
    var table = mutableMapOf<Key<String>, Int>()
    table.put(Key.Code("alpha".clone()), 10)
    table.put(Key.Code("beta".clone()), 20)
    table.put(Key.Empty, 30)
    table.put(Key.Code("alpha".clone()), 11)
    println("${table.get(Key.Code("alpha".clone())) ?: -1} ${table.get(Key.Code("beta".clone())) ?: -1} ${table.get(Key.Empty) ?: -1} ${table.get(Key.Code("gamma".clone())) ?: -1}")
    val removed = table.remove(Key.Code("beta".clone()))
    println("${removed ?: -1} ${table.get(Key.Code("beta".clone())) ?: -1}")
}
"#,
        b"11 20 30 -1\n20 -1\n",
    );
}

#[test]
fn map_remove_elvis_works_in_val_and_interpolation_on_both_entries() {
    assert_both_native_entries(
        r#"value class Wrap<T>(val value: T)

fun main(): Unit {
    var ints = mutableMapOf<Int, Int>()
    ints.put(1, 10)
    val hit = ints.remove(1) ?: -1
    val miss = ints.remove(1) ?: -2
    println("${hit} ${miss}")
    ints.put(2, 20)
    println("${ints.remove(2) ?: -1} ${ints.remove(2) ?: -9}")

    var strings = mutableMapOf<String, Int>()
    strings.put("a".clone(), 30)
    println("${strings.remove("a".clone()) ?: -1} ${strings.remove("a".clone()) ?: -9}")

    var wraps = mutableMapOf<Wrap<String>, Int>()
    wraps.put(Wrap("k".clone()), 40)
    println("${wraps.remove(Wrap("k".clone())) ?: -1} ${wraps.remove(Wrap("k".clone())) ?: -9}")
}
"#,
        b"10 -2\n20 -9\n30 -9\n40 -9\n",
    );
}

#[test]
fn concrete_generic_enum_keys_with_value_class_payloads_work_on_both_entries() {
    assert_both_native_entries(
        r#"value class Tag(val a: Int, val b: Boolean)
enum class Key<T> {
    Code(value: T),
    Empty
}

fun main(): Unit {
    var table = mutableMapOf<Key<Tag>, Int>()
    table.put(Key.Code(Tag(5, true)), 10)
    table.put(Key.Code(Tag(5, false)), 20)
    table.put(Key.Empty, 30)
    table.put(Key.Code(Tag(5, true)), 11)
    println("${table.get(Key.Code(Tag(5, true))) ?: -1} ${table.get(Key.Code(Tag(5, false))) ?: -1} ${table.get(Key.Empty) ?: -1} ${table.get(Key.Code(Tag(6, true))) ?: -1}")
    val removed = table.remove(Key.Code(Tag(5, false)))
    println("${removed ?: -1} ${table.get(Key.Code(Tag(5, false))) ?: -1}")
}
"#,
        b"11 20 30 -1\n20 -1\n",
    );
}

#[test]
fn chained_map_remove_elvis_works_on_both_entries() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    var m = mutableMapOf<Int, Int>()
    m.put(2, 20)
    m.put(3, 30)
    val a = m.remove(1) ?: m.remove(2) ?: -1
    val b = m.remove(2) ?: (m.remove(3) ?: -2)
    val c = m.remove(2) ?: m.remove(3) ?: -3
    println("${a} ${b} ${c}")

    var s = mutableMapOf<String, Int>()
    s.put("b".clone(), 40)
    val ka = "a".clone()
    val kb = "b".clone()
    val d = s.remove(ka) ?: s.remove(kb) ?: -4
    val e = s.remove(kb) ?: s.get(kb) ?: -5
    println("${d} ${e}")
}
"#,
        b"20 30 -3\n40 -5\n",
    );
}

#[test]
fn inout_mutable_map_put_and_remove_elvis_work_on_both_entries() {
    assert_both_native_entries(
        r#"fun putEntry(inout m: MutableMap<Int, Int>, k: Int, v: Int): Unit {
    m.put(k, v)
}

fun takeOrThrow(inout m: MutableMap<Int, Int>, k: Int): Int =
    m.remove(k) ?: error("missing")

fun takeOrDefault(inout m: MutableMap<Int, Int>, k: Int): Int {
    val v = m.remove(k) ?: return -1
    return v
}

fun putString(inout m: MutableMap<String, Int>, k: String, v: Int): Unit {
    m.put(k.clone(), v)
}

fun takeStringOrDefault(inout m: MutableMap<String, Int>, borrow k: String): Int =
    m.remove(k) ?: -9

fun main(): Unit {
    var m = mutableMapOf<Int, Int>()
    putEntry(&m, 1, 10)
    putEntry(&m, 2, 20)
    val a = takeOrThrow(&m, 1)
    val b = takeOrDefault(&m, 1)
    val c = takeOrDefault(&m, 2)
    println("${a} ${b} ${c} ${m.size}")

    var s = mutableMapOf<String, Int>()
    putString(&s, "x".clone(), 42)
    val d = takeStringOrDefault(&s, "x".clone())
    val e = takeStringOrDefault(&s, "x".clone())
    println("${d} ${e} ${s.size}")
}
"#,
        b"10 -1 20 0\n42 -9 0\n",
    );
}

#[test]
fn inout_mutable_map_read_ops_and_subscript_write_work_on_both_entries() {
    assert_both_native_entries(
        r#"fun touchAndRead(inout m: MutableMap<Int, Int>, k: Int, v: Int): Int {
    val before = m.size
    val had = if (k in m) 1 else 0
    m[k] = v
    val hasAfter = if (m.contains(k) && k !in m == false) 1 else 0
    val got = m.get(k) ?: -1
    val sub = m[k] ?: -2
    val after = m.size
    return before * 1000 + had * 100 + hasAfter * 10 + after + got + sub
}

fun readStringKey(inout m: MutableMap<String, Int>, borrow k: String): Int {
    if (k !in m) {
        return -1
    }
    val viaGet = m.get(k) ?: -2
    val viaSub = m[k] ?: -3
    return m.size * 100 + viaGet + viaSub
}

fun main(): Unit {
    var m = mutableMapOf<Int, Int>()
    val r1 = touchAndRead(&m, 1, 5)
    val r2 = touchAndRead(&m, 1, 7)
    val r3 = touchAndRead(&m, 2, 3)
    println("${r1} ${r2} ${r3} ${m.size}")

    var s = mutableMapOf<String, Int>()
    s["k".clone()] = 11
    val sr1 = readStringKey(&s, "k".clone())
    val sr2 = readStringKey(&s, "miss".clone())
    println("${sr1} ${sr2}")
}
"#,
        b"21 1125 1018 2\n122 -1\n",
    );
}

#[test]
fn concrete_generic_range_map_keys_work_on_both_entries() {
    assert_both_native_entries(
        r#"value class BoxedKey<T>(val item: T)
enum class RangeKey<T> {
    Span(range: T),
    Empty
}

fun main(): Unit {
    var m1 = mutableMapOf<BoxedKey<IntRange>, Int>()
    m1.put(BoxedKey<IntRange>(1..3), 10)
    m1.put(BoxedKey<IntRange>(1..<4), 11)
    m1.put(BoxedKey<IntRange>(5..7), 20)
    println("${m1.size} ${m1.get(BoxedKey<IntRange>(1..3)) ?: -1} ${m1.get(BoxedKey<IntRange>(5..<8)) ?: -1} ${m1.get(BoxedKey<IntRange>(2..3)) ?: -1}")

    var m2 = mutableMapOf<RangeKey<LongRange>, Int>()
    m2.put(RangeKey.Span(1L..4L), 30)
    m2.put(RangeKey.Empty, 40)
    m2.put(RangeKey.Span(1L..<5L), 31)
    println("${m2.size} ${m2.get(RangeKey.Span(1L..4L)) ?: -1} ${m2.get(RangeKey.Empty) ?: -1} ${m2.get(RangeKey.Span(2L..4L)) ?: -1}")
}
"#,
        b"2 11 20 -1\n2 31 40 -1\n",
    );
}


