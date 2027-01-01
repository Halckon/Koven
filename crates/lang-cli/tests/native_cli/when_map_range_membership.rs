//! SPEC-1389（Guide 06 `when` 条件）：`in m` / `!in m` 的 Map 键与 `in r` 的 Range 值。
use super::assert_both_native_entries;

/// String 主体的具名、`own` / Borrow 形参与临时形式都能在多个条件里查找，且只被借用。
#[test]
fn string_keys_are_borrowed_across_every_condition() {
    assert_both_native_entries(
        r#"
fun nm(k: Int): String = "n${k}"
fun mk(t: String): Map<String, Int> { println("mk ${t}"); return mapOf(t.clone() to 1) }
fun owned(own w: String, m: Map<String, Int>): Int = when (w) {
    in m -> 1
    "z" -> 2
    in mk("q"), !in mk("r") -> 3
    else -> 4
}
fun lent(borrow w: String, borrow m: MutableMap<String, Int>): Int = when (w) { !in m, in mk("n1") -> 1; else -> 2 }
fun main(): Unit {
    val m = mapOf(nm(1) to 1, nm(2) to 2)
    println("${owned("n1", m)} ${owned("z", m)}")
    println("${owned("q", m)}")
    println("${owned("r", m)}")
    val w = nm(2)
    when (w) { in m -> println("hit ${w}"); else -> println("miss") }
    when (nm(9)) { in m -> println("hit"); in mk("n9") -> println("late"); else -> println("miss") }
    var mm = mutableMapOf<String, Int>()
    mm.put(nm(1), 1)
    println("${lent("n1", mm)}")
    println("${lent("n3", mm)} ${m.size} ${w}")
}
"#,
        b"1 2\nmk q\n3\nmk q\nmk r\n4\nhit n2\nmk n9\nlate\nmk n1\n1\n1 2 n2\n",
    );
}

/// 临时 Map 连同其中的资源值在判定后析构，早于分支体。
#[test]
fn temporary_maps_are_dropped_before_the_selected_branch() {
    assert_both_native_entries(
        r#"
class Res(val t: String) { deinit() { println("drop ${t}") } }
fun mk(t: String): Map<String, Res> { println("mk ${t}"); return mapOf(t.clone() to Res(t.clone())) }
fun main(): Unit {
    when ("b${1}") { in mk("a") -> println("a"); in mk("b1") -> println("b"); else -> println("no") }
    when (2) { in mapOf(1 to Res("i")) -> println("a"); else -> println("no") }
    println("end")
}
"#,
        b"mk a\ndrop a\nmk b1\ndrop b1\nb\ndrop i\nno\nend\n",
    );
}

/// 非空主体可在可空键中查找；判空后的 Map 与值类型仍是类型参数的 Map 都可作右侧。
#[test]
fn widened_keys_and_narrowed_maps_are_supported() {
    assert_both_native_entries(
        r#"
fun guarded(m: Map<Int, Int>?, k: Int): Int { if (m == null) { return -1 }; return when (k) { in m -> 1; else -> 0 } }
fun named(m: Map<String, Int>?, k: String): Int { if (m == null) { return -1 }; return when (k) { in m -> 1; else -> 0 } }
fun <V : Copyable> has(k: Int, m: Map<Int, V>): Boolean = when (k) { in m -> true; else -> false }
fun main(): Unit {
    var m = mutableMapOf<Int?, Int>()
    m.put(null, 0)
    m.put(3, 1)
    when (3) { in m -> println("three"); else -> println("no") }
    val q = 4
    when (q) { in m -> println("four"); !in m -> println("absent"); else -> println("no") }
    println("${guarded(null, 1)} ${guarded(mapOf(1 to 2), 1)} ${guarded(mapOf(1 to 2), 2)}")
    println("${named(null, "a")} ${named(mapOf("a" to 2), "a")} ${named(mapOf("a" to 2), "b")}")
    println("${has(1, mapOf(1 to 2))} ${has(1, mapOf(2 to 'a'))}")
}
"#,
        b"three\nabsent\n-1 1 0\n-1 1 0\ntrue false\n",
    );
}

/// Range 变量、调用结果与字段；`Int?` 主体按非空值比较。
#[test]
fn range_values_are_evaluated_once_per_tried_condition() {
    assert_both_native_entries(
        r#"
class Bounds(val r: IntRange)
fun upTo(n: Int): IntRange { println("upTo"); return 1..n }
fun main(): Unit {
    val r = 1..3
    val b = Bounds(5..6)
    val q: Int? = 6
    val longs = 1L..9L
    when (2) { in r -> println("r"); in upTo(4) -> println("late"); else -> println("no") }
    when (5) { in r -> println("r"); in upTo(4) -> println("call"); in b.r -> println("field"); else -> println("no") }
    when (q) { null -> println("null"); in b.r -> println("q"); else -> println("no") }
    when (7L) { !in longs -> println("no"); else -> println("long") }
}
"#,
        b"r\nupTo\nfield\nq\nlong\n",
    );
}

#[test]
fn map_field_and_inout_mutable_map_when_membership_hit_and_miss() {
    assert_both_native_entries(
        r#"
class H(val other: Map<String, Int>, val m: Map<String, Int>)
class O(val h: H)
fun hasIn(h: H, k: String): Int = when (k) { in h.m -> 1; else -> 0 }
fun hasNotIn(h: H, k: String): Int = when (k) { !in h.m -> 1; else -> 0 }
fun deepIn(o: O, k: String): Int = when (k) { in o.h.m -> 1; else -> 0 }
fun inoutStrIn(inout m: MutableMap<String, Int>, k: String): Int = when (k) { in m -> 1; else -> 0 }
fun inoutStrNotIn(inout m: MutableMap<String, Int>, k: String): Int = when (k) { !in m -> 1; else -> 0 }
fun inoutIntIn(inout m: MutableMap<Int, String>, k: Int): Int = when (k) { in m -> 1; else -> 0 }
fun main(): Unit {
    val h = H(mapOf("only_other" to 1), mapOf("hit" to 2))
    println("${hasIn(h, "hit")} ${hasIn(h, "only_other")} ${hasNotIn(h, "hit")} ${hasNotIn(h, "only_other")}")
    val o = O(H(mapOf("only_other" to 1), mapOf("deep" to 3)))
    println("${deepIn(o, "deep")} ${deepIn(o, "only_other")}")
    var ms = mutableMapOf<String, Int>()
    ms.put("a", 10)
    println("${inoutStrIn(&ms, "a")} ${inoutStrIn(&ms, "b")} ${inoutStrNotIn(&ms, "a")} ${inoutStrNotIn(&ms, "b")}")
    var mi = mutableMapOf<Int, String>()
    mi.put(7, "ok")
    println("${inoutIntIn(&mi, 7)} ${inoutIntIn(&mi, 8)}")
}
"#,
        b"1 0 0 1\n1 0\n1 0 0 1\n1 0\n",
    );
}
