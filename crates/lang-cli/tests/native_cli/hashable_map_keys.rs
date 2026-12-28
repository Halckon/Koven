//! SPEC-1388：Guide 03 的 Hashable 键：`Unit`、`T?` 以及字段或载荷全部满足的结构类型。
use super::assert_both_native_entries;

#[test]
fn generic_inline_enum_map_keys_keep_case_and_field_identity() {
    assert_both_native_entries(
        r#"
value class Pair<T>(val wide: T, val lane: Int)
enum class Key { Count(count: Pair<Long>), Alternate(alternate: Pair<Long>), Window(window: Pair<IntRange>), Empty }

fun count(index: Int, lane: Int): Key = Key.Count(Pair((index.toLong() shl 32L) or 1L, lane))
fun read(table: Map<Key, Int>, key: Key): Int? = table[key]

fun main(): Unit {
    var table = mutableMapOf<Key, Int>()
    val first = count(3, 7)
    val alternate = Key.Alternate(Pair(12884901889L, 7))
    table.put(alternate, 41)
    table.put(Key.Empty, 42)
    table.put(Key.Window(Pair(1..3, 7)), 43)
    table.put(Key.Window(Pair(5..<5, 7)), 44)
    var index = 0
    while (index < 48) {
        table.put(count(index, 7), index)
        index = index + 1
    }

    val same = Key.Count(Pair(12884901889L, 7))
    if (table[same] != 3 || count(3, 8) in table || table[alternate] != 41) { error("case and fields") }
    table[same] = 103
    if (table.size != 52 || table[first] != 103) { error("overwrite equal key") }
    if (table.remove(Key.Window(Pair(1..<4, 7))) != 43) { error("range sequence key") }
    if (table.remove(same) != 103 || first in table || alternate !in table) { error("remove equal key") }
    table.put(first, 203)
    val fixed = table.consume()
    if (read(fixed, Key.Empty) != 42 || fixed[Key.Window(Pair(2..1, 7))] != 44) { error("empty sequence key") }
    if (read(fixed, same) != 203 || read(fixed, count(1, 7)) != 1) { error("rehash retained keys") }
    println("generic inline enum map keys")
}
"#,
        b"generic inline enum map keys\n",
    );
}

#[test]
fn nullable_string_keys_distinguish_missing_empty_and_owned_bytes() {
    assert_both_native_entries(
        r#"
value class RegionKey(val region: String?, val tier: Int)

fun read(table: Map<String?, Int>, key: String?): Int? = table[key]

fun verifyStructuralKeys(): Unit {
    var table = mutableMapOf<RegionKey, Int>()
    table.put(RegionKey(null, 4), 10)
    table.put(RegionKey("北\0部".clone(), 4), 20)
    val absent = RegionKey(null, 4)
    val found = RegionKey("北\0部".clone(), 4)
    val missing = RegionKey("北\0部".clone(), 5)
    if (table[absent] != 10 || table[found] != 20 || table.contains(missing)) {
        error("nullable string field")
    }
}

fun main(): Unit {
    var table = mutableMapOf<String?, Int>()
    val absent: String? = null
    val empty: String? = "".clone()
    val original: String? = "北\0部".clone()
    table.put(absent, 1)
    table.put(empty, 2)
    table.put(original, 3)

    val noKey: String? = null
    val emptyKey: String? = ""
    val query: String? = "北\0部".clone()
    val miss: String? = "北\0间".clone()
    if (table[noKey] != 1 || table[emptyKey] != 2 || table[query] != 3 || table.contains(miss)) {
        error("nullable key identity")
    }
    val replacement: String? = "北\0部".clone()
    table.put(replacement, 4)
    if (table.size != 3 || table.remove(query) != 4 || table.contains(query)) {
        error("replace and remove")
    }
    val fixed = table.consume()
    if (read(fixed, noKey) != 1 || read(fixed, emptyKey) != 2 || read(fixed, query) != null) {
        error("borrow across calls")
    }
    verifyStructuralKeys()
    println("nullable string keys")
}
"#,
        b"nullable string keys\n",
    );
}

#[test]
fn nullable_scalar_map_keys_keep_absent_and_present_values_distinct() {
    assert_both_native_entries(
        r#"
fun inspectInts(): Unit {
    var table = mutableMapOf<Int?, Int>()
    val absent: Int? = null
    table.put(absent, 11)
    table.put(0, 22)
    table.put(-1, 33)
    table[null] = 44
    if (table.size != 3 || table[null] != 44 || table[0] != 22 || table[-1] != 33) {
        error("nullable integer identity")
    }
    if (absent !in table || 0 !in table || 1 in table) { error("nullable contains") }
    if (table.remove(null) != 44 || absent in table || table[0] != 22) {
        error("remove null without removing zero")
    }
    table.put(absent, 55)
    val fixed = table.consume()
    for ((key, value) in fixed) {
        if (key == null) {
            if (value != 55) { error("iteration lost the null tag") }
            println("null")
        } else {
            println(value.toString())
        }
    }
}

fun inspectBorrowedKeys(): Unit {
    var table = mutableMapOf<Int?, Int>()
    val absent: Int? = null
    table.put((absent), 7)
    table.put(0, 11)
    if (table[(absent)] != 7 || !table.contains(absent)) { error("grouped null key") }
    if (table.size == 2) {
        borrow val present = table.requireValue(0)
        if (present != 11) { error("borrow with a promoted key") }
    }
    if (table.size == 2) {
        borrow val missing = table.requireValue((absent))
        if (missing != 7) { error("borrow with a null key") }
    }
    if (table.remove((absent)) != 7 || table[0] != 11) { error("borrow kept the key live") }
}

fun inspectOtherScalars(): Unit {
    var flags = mutableMapOf<Boolean?, Int>()
    flags.put(null, 1)
    flags.put(false, 2)
    flags.put(true, 3)
    flags.put(false, 12)
    if (flags.size != 3 || flags[null] != 1 || flags[false] != 12 || flags[true] != 3) {
        error("nullable Boolean identity")
    }
    var marks = mutableMapOf<Char?, Int>()
    marks.put(null, 4)
    marks.put('中', 5)
    marks.put('😀', 6)
    if (marks.remove('😀') != 6 || marks[null] != 4 || marks['中'] != 5 || marks.size != 2) {
        error("nullable Char identity")
    }
}

fun main(): Unit {
    inspectInts()
    inspectBorrowedKeys()
    inspectOtherScalars()
    println("nullable scalar map keys")
}
"#,
        b"22\n33\nnull\nnullable scalar map keys\n",
    );
}

#[test]
fn nullable_scalar_fields_participate_in_value_class_and_enum_map_keys() {
    assert_both_native_entries(
        r#"
value class FieldKey(val number: Int?, val flag: Boolean?)
enum class EntryKey { Record(key: FieldKey), Alternate(key: FieldKey), Empty }

fun main(): Unit {
    val absent = FieldKey(null, false)
    val zero = FieldKey(0, false)
    val other = FieldKey(null, null)
    var fields = mutableMapOf<FieldKey, Int>()
    fields.put(absent, 7)
    fields.put(zero, 8)
    fields.put(other, 9)
    if (fields[FieldKey(null, false)] != 7 || fields[zero] != 8 || fields[other] != 9) {
        error("nullable field identity")
    }

    var entries = mutableMapOf<EntryKey, Int>()
    entries.put(EntryKey.Record(absent), 10)
    entries.put(EntryKey.Alternate(absent), 20)
    entries.put(EntryKey.Record(zero), 30)
    entries.put(EntryKey.Empty, 40)
    entries.put(EntryKey.Record(FieldKey(null, false)), 50)
    if (entries.size != 4 || entries[EntryKey.Record(absent)] != 50 ||
        entries[EntryKey.Alternate(absent)] != 20 || entries[EntryKey.Empty] != 40 ||
        entries[EntryKey.Record(other)] != null) {
        error("nullable field or enum tag")
    }
    if (entries.remove(EntryKey.Record(absent)) != 50 || entries[EntryKey.Record(zero)] != 30) {
        error("remove nullable enum key")
    }
    println("nullable structural map keys")
}
"#,
        b"nullable structural map keys\n",
    );
}

#[test]
fn unit_map_key_direct_uses_the_single_unit_value() {
    assert_both_native_entries(
        r#"
fun nothing(note: String): Unit { println(note) }
fun main(): Unit {
    var map = mutableMapOf<Unit, Int>()
    map.put(nothing("insert"), 12)
    if (nothing("contains") !in map) { error("contains") }
    if (map[nothing("lookup")] != 12) { error("lookup") }
    block {
        borrow val item = map.requireValue(nothing("require"))
        if (item != 12) { error("borrow") }
    }
    if (!map.withValue(nothing("callback key"), { item ->
        if (item != 12) { error("callback") }
        println("called")
    })) { error("present callback") }
    map[nothing("overwrite")] = 13
    if (map.size != 1 || map.remove(nothing("remove")) != 13) { error("overwrite") }
    if (map.contains(nothing("absent"))) { error("absent") }
    println("unit map")
}
"#,
        b"insert\ncontains\nlookup\nrequire\ncallback key\ncalled\noverwrite\nremove\nabsent\nunit map\n",
    );
}

#[test]
fn unit_map_key_iteration_retains_the_key_and_value_bindings() {
    assert_both_native_entries(
        r#"
fun nothing(): Unit { println("key") }
fun main(): Unit {
    var map = mutableMapOf<Unit, Int>()
    map.put(nothing(), 7)
    val fixed = map.consume()
    for ((key, value) in fixed) {
        println(value.toString())
    }
}
"#,
        b"key\n7\n",
    );
}

#[test]
fn unit_map_key_enum_payloads_preserve_other_fields() {
    assert_both_native_entries(
        r#"
enum class Key { Only(token: Unit), Left(token: Unit, code: Int), Right(code: Int, token: Unit), Empty }
fun nothing(note: String): Unit { println(note) }
fun main(): Unit {
    var map = mutableMapOf<Key, Int>()
    map.put(Key.Only(nothing("first")), 10)
    map.put(Key.Only(nothing("overwrite")), 11)
    map.put(Key.Left(nothing("left"), 7), 12)
    map.put(Key.Right(7, nothing("right")), 13)
    map.put(Key.Empty, 14)
    if (map.size != 4) { error("size") }
    if (map.get(Key.Only(nothing("look"))) != 11) { error("unit") }
    if (map.contains(Key.Left(nothing("left search"), 8))) { error("mixed miss") }
    if (map.remove(Key.Left(nothing("remove"), 7)) != 12) { error("mixed hit") }
    val fixed = map.consume()
    if (fixed[Key.Right(7, nothing("right search"))] != 13 || fixed[Key.Empty] != 14) { error("tag") }
    println("unit enum map")
}
"#,
        b"first\noverwrite\nleft\nright\nlook\nleft search\nremove\nright search\nunit enum map\n",
    );
}

#[test]
fn unit_map_key_value_classes_work_directly_and_as_enum_payloads() {
    assert_both_native_entries(
        r#"
value class Key(val token: Unit, val code: Int)
enum class Wrapped { First(key: Key), Second(key: Key) }
fun nothing(note: String): Unit { println(note) }
fun main(): Unit {
    var direct = mutableMapOf<Key, Int>()
    direct.put(Key(nothing("new"), 7), 1)
    if (direct[Key(nothing("read"), 7)] != 1) { error("value class key") }
    if (direct.contains(Key(nothing("miss"), 8))) { error("value class field") }

    var wrapped = mutableMapOf<Wrapped, Int>()
    wrapped.put(Wrapped.First(Key(nothing("wrap"), 7)), 2)
    if (wrapped.contains(Wrapped.Second(Key(nothing("tag"), 7)))) { error("wrong tag") }
    if (wrapped[Wrapped.First(Key(nothing("match"), 7))] != 2) { error("nested key") }
    println("value class unit payload")
}
"#,
        b"new\nread\nmiss\nwrap\ntag\nmatch\nvalue class unit payload\n",
    );
}

#[test]
fn nullable_nominal_and_range_keys_keep_presence_apart_from_payload() {
    assert_both_native_entries(
        r#"
value class P(val x: Int, val y: Int)
enum class E { A, B(n: Int), C(p: P) }
fun main(): Unit {
    var a = mutableMapOf<P?, Int>()
    val np: P? = null
    val zp: P? = P(0, 0)
    a.put(np, 1)
    a.put(zp, 2)
    a.put(P(0, 1), 3)
    if (a[np] != 1 || a[P(0, 0)] != 2 || a.size != 3) { error("P?") }
    if (a.remove(np) != 1 || np in a || zp !in a) { error("P? rm") }
    var b = mutableMapOf<E?, Int>()
    val ne: E? = null
    b.put(ne, 1)
    b.put(E.A, 2)
    b.put(E.B(0), 3)
    b.put(E.C(P(0, 0)), 4)
    if (b[ne] != 1 || b[E.A] != 2 || b[E.B(0)] != 3 || b[E.C(P(0, 0))] != 4 || b.contains(E.B(1))) { error("E?") }
    var r = mutableMapOf<IntRange?, Int>()
    val nr: IntRange? = null
    r.put(nr, 1)
    r.put(2..1, 2)
    r.put(1..3, 3)
    if (r[nr] != 1 || r[5..<5] != 2 || r[1..<4] != 3) { error("range?") }
    println("nullable nominal")
}
"#,
        b"nullable nominal\n",
    );
}

#[test]
fn move_only_structural_keys_compare_nested_nullable_strings() {
    assert_both_native_entries(
        r#"
value class S(val s: String?, val n: Int?)
enum class T { Empty, One(s: String), Two(s: String?, k: S), Three(k: S?) }
fun mk(a: String): S = S("${a}!", null)
fun look(m: Map<S, Int>, k: S): Int? = m[k]
fun lookn(m: Map<S?, Int>, k: S?): Int? = m[k]
fun lookt(m: Map<T, Int>, k: T): Int? = m[k]
fun main(): Unit {
    var m = mutableMapOf<S, Int>()
    m.put(mk("a"), 1)
    m.put(S(null, 0), 2)
    m.put(S("", null), 3)
    m.put(S(null, null), 4)
    m.put(mk("a"), 5)
    if (m.size != 4 || m[mk("a")] != 5 || m[S(null, 0)] != 2 || m[S("", null)] != 3) { error("S") }
    if (m.remove(mk("a")) != 5) { error("rm") }
    val q = S("", null)
    val f = m.consume()
    if (look(f, q) != 3 || look(f, q) != 3) { error("borrow") }
    var nm = mutableMapOf<S?, Int>()
    val none: S? = null
    nm.put(none, 1)
    nm.put(mk("b"), 2)
    nm.put(mk("b"), 3)
    val qb: S? = mk("b")
    if (lookn(nm.consume(), qb) != 3) { error("S?") }
    var t = mutableMapOf<T, Int>()
    t.put(T.Empty, 1)
    t.put(T.One("x".clone()), 2)
    t.put(T.Two(null, mk("c")), 3)
    t.put(T.Two("", mk("c")), 4)
    t.put(T.Three(null), 5)
    t.put(T.Three(mk("d")), 6)
    t.put(T.Three(mk("d")), 7)
    if (t.size != 6 || t[T.Empty] != 1 || t[T.One("x")] != 2 || t[T.Two(null, mk("c"))] != 3) { error("T1") }
    if (t[T.Two("", mk("c"))] != 4 || t[T.Three(null)] != 5) { error("T2") }
    val k3 = T.Three(mk("d"))
    val ft = t.consume()
    if (lookt(ft, k3) != 7) { error("T3") }
    var total = 0
    for ((k, v) in ft) { total = total + v }
    if (total != 22) { error("iteration") }
    println("move keys")
}
"#,
        b"move keys\n",
    );
}

#[test]
fn hashable_bounds_and_map_keys_admit_the_same_types() {
    assert_both_native_entries(
        r#"
fun <K : Hashable> tally(inout m: MutableMap<K, Int>, own k: K): Unit { m.put(k, 1) }
fun <K : Hashable> has(m: Map<K, Int>, k: K): Boolean = m.contains(k)
value class Box2<T>(val v: T, val n: Int)
enum class Slot<T> { Held(value: T), Twin(left: T, right: T), Free }
fun <T : Equatable> same(left: T, right: T): Boolean = left == right
fun wrapped(m: Map<Box2<String?>, Int>, k: Box2<String?>): Int? = m[k]
fun n(): Unit { println("u") }
fun main(): Unit {
    var a = mutableMapOf<String?, Int>()
    val none: String? = null
    tally<String?>(&a, null)
    tally<String?>(&a, "x".clone())
    val fa = a.consume()
    val x: String? = "x"
    if (!has(fa, none) || !has(fa, x)) { error("generic String?") }
    var u = mutableMapOf<Unit, Int>()
    tally(&u, n())
    if (!has(u.consume(), n())) { error("generic Unit") }
    var w = mutableMapOf<Box2<String?>, Int>()
    w.put(Box2<String?>(null, 1), 4)
    w.put(Box2<String?>("k".clone(), 1), 5)
    val q = Box2<String?>("k".clone(), 1)
    if (wrapped(w.consume(), q) != 5) { error("wrapped") }
    val held: Slot<Int?> = Slot.Held(null)
    val zero: Slot<Int?> = Slot.Held(0)
    val twin: Slot<Slot<Int?>> = Slot.Twin(held, zero)
    val swapped: Slot<Slot<Int?>> = Slot.Twin(zero, held)
    if (!same(twin, twin) || same(twin, swapped)) { error("Hashable implies Equatable") }
    var slots = mutableMapOf<Slot<Slot<Int?>>, Int>()
    slots.put(twin, 1)
    slots.put(swapped, 2)
    if (slots.size != 2 || !has(slots.consume(), swapped)) { error("nested generic key") }
    println("generic")
}
"#,
        b"u\nu\ngeneric\n",
    );
}

#[test]
fn nullable_keys_survive_growth_and_scoped_value_access() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var m = mutableMapOf<String?, Int>()
    m.put(null, -1)
    val none: String? = null
    m.put("", -2)
    var i = 0
    while (i < 200) { m.put("k${i}", i); i = i + 1 }
    i = 0
    while (i < 200) { if (m["k${i}"] != i) { error("lost") }; i = i + 1 }
    if (m[none] != -1 || m[""] != -2 || m.size != 202) { error("special") }
    i = 0
    while (i < 200) { if (m.remove("k${i}") != i) { error("rm") }; i = i + 2 }
    if (m.size != 102) { error("size") }
    var u = mutableMapOf<Int?, String>()
    i = 0
    while (i < 100) { u.put(i, "v${i}"); i = i + 1 }
    u.put(null, "nil")
    if (u.withValue(null, { v -> println(v) })) { println("found") }
    borrow val z = u.requireValue(0)
    println(z)
}
"#,
        b"nil\nfound\nv0\n",
    );
}

#[test]
fn temporary_nullable_string_keys_release_after_scoped_access() {
    assert_both_native_entries(
        r#"
fun missing(): Int? { println("k"); return null }
fun opt(b: Boolean): String? = if (b) { "x".clone() } else { null }
fun main(): Unit {
    var m = mutableMapOf<String?, Int>(opt(true) to 1, opt(false) to 2)
    if (!m.withValue(opt(true), { v -> println(v.toString()) })) { error("cb") }
    borrow val r = m.requireValue(opt(false))
    println(r.toString())
}
"#,
        b"1\n2\n",
    );
}
