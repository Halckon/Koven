//! SPEC-0981（Guide 06 `when` 分支中的顺序容器包含性）：subject 与容器只被借用，条件惰性求值。
use super::assert_both_native_entries;

/// 未 import 任何包：四种容器命中、未命中与取反；`View` 只查视图范围；`NaN` 不被包含。
#[test]
fn selectors_run_on_every_sequential_container() {
    assert_both_native_entries(
        r#"import koven.algorithms.drop

fun window(x: Int, view: View<Int>): Int = when (x) { in view -> 1; else -> 0 }

fun main(): Unit {
    val l = listOf(1, 2, 3, 2)
    val m = mutableListOf(4, 5)
    val a = arrayOf(7, 8, 9)
    for (x in listOf(2, 5, 9, 6)) {
        val at = when (x) { in l -> "l"; in m -> "m"; !in a -> "none"; else -> "a" }
        println(at)
    }
    println("${window(3, l.drop(2))} ${window(1, l.drop(2))}")
    when (0.0 / 0.0) { in listOf(0.0 / 0.0) -> println("nan"); 1.5, !in listOf(1.5) -> println("absent") }
    when ('b') { in arrayOf('a', 'b') -> println("char") }
    when (l.size) { in listOf<Int>() -> println("empty"); else -> println("${l.size} ${m.size} ${a.size}") }
}
"#,
        b"l\nm\na\nnone\n1 0\nabsent\nchar\n4 2 3\n",
    );
}

/// 可空、枚举与值类主体；非空主体可以在可空元素的容器中查找。
#[test]
fn copyable_subjects_keep_their_type() {
    assert_both_native_entries(
        r#"
enum class Color { Red, Green, Blue }
value class Point(val x: Int, val y: Int)

fun optional(x: Int?): String = when (x) {
    in listOf<Int?>(null, 1) -> "listed"
    2, null -> "two"
    !in arrayOf<Int?>(3) -> "other"
    else -> "three"
}
fun color(c: Color): String = when (c) { in listOf(Color.Red, Color.Blue) -> "rb"; Color.Green -> "g"; else -> "?" }

fun main(): Unit {
    println("${optional(null)} ${optional(1)} ${optional(2)} ${optional(3)} ${optional(4)}")
    println("${color(Color.Red)} ${color(Color.Green)} ${color(Color.Blue)}")
    val p = Point(1, 2)
    when (p) { in listOf(Point(2, 1)) -> println("no"); in listOf(Point(1, 2)) -> println("point ${p.y}") }
    val n = 1
    when (n) { in listOf<Int?>(1) -> println("widened") }
    when (true) { in listOf(true) -> println("bool"); else -> println("no") }
}
"#,
        b"listed listed two three other\nrb g rb\npoint 2\nwidened\nbool\n",
    );
}

/// 条件轮到时才求值容器；先前条件命中后不再求值。`return` 退出时后续条件不求值。
#[test]
fn containers_are_evaluated_lazily_in_source_order() {
    assert_both_native_entries(
        r#"
fun subject(value: Int): Int { println("subject"); return value }
fun pick(tag: String, value: Int): Int { println(tag); return value }
fun mk(tag: String, value: Int): List<Int> { println(tag); return listOf(value) }
fun select(value: Int): Int = when (subject(value)) {
    pick("a", 1) -> 1
    in mk("b", 2), in mk("c", 3) -> 2
    in mk("d", 4) -> 3
    else -> 4
}
fun early(word: String, stop: Boolean): Int {
    return when (word) {
        in (if (stop) { println("stop"); return 9 } else { listOf("x") }) -> 1
        in listOf(word.clone()) -> { println("own ${word}"); 2 }
        else -> 3
    }
}
fun main(): Unit {
    println("${select(2)}")
    println("${select(4)}")
    println("${early("w".clone(), true)} ${early("w".clone(), false)} ${early("x".clone(), false)}")
}
"#,
        b"subject\na\nb\n2\nsubject\na\nb\nc\nd\n3\nstop\nown w\n9 2 1\n",
    );
}

/// String 主体的具名、借用、临时与可空形式都只被借用；具名容器判定后仍可用。
#[test]
fn string_subjects_and_named_containers_stay_usable() {
    assert_both_native_entries(
        r#"
fun nm(k: Int): String = "n${k}"
fun borrowed(borrow word: String, borrow names: List<String>): Int = when (word) {
    "z" -> 0
    in names -> 1
    !in listOf(nm(8), nm(9)) -> 2
    else -> 3
}
fun optional(word: String?): String = when (word) {
    in listOf<String?>("a".clone(), null) -> "listed"
    "b" -> "b"
    else -> "other"
}
fun widened(word: String): Boolean = when (word) { in listOf<String?>("a".clone(), null) -> true; else -> false }
fun contains(source: List<String>, element: String): Boolean = false

fun main(): Unit {
    val names = listOf(nm(1), nm(2))
    val word = nm(2)
    when (word) { in names -> println("hit ${word}"); else -> println("miss") }
    when (word) { !in names -> println("absent"); else -> println("again ${word} ${names.size}") }
    when (nm(3)) { in names -> println("hit"); else -> println("temporary") }
    println("${borrowed(word, names)} ${borrowed(nm(8), names)} ${borrowed(nm(7), names)} ${borrowed("z", names)}")
    println("${optional("a")} ${optional(null)} ${optional("b")} ${optional("c")}")
    println("${widened("a")} ${widened("c")}")
    println("${word} ${names[0]}")
}
"#,
        b"hit n2\nagain n2 2\ntemporary\n1 3 2 0\nlisted listed b other\ntrue false\nn2 n1\n",
    );
}

/// 主体与字段容器所在的资源对象只析构一次，条件判定不提前结束它们的词法作用域。
/// 临时容器自身的析构点由 `type_when_sequential_membership.rs` 的所有权事实固定。
#[test]
fn owners_behind_the_subject_and_container_are_dropped_once() {
    assert_both_native_entries(
        r#"
class Probe(val tag: String, val id: Int) { deinit() { println("drop ${tag}") } }
class Bag(val probe: Probe, val ids: List<Int>)
fun bag(own tag: String, id: Int): Bag { println("make ${tag}"); return Bag(Probe(tag, id), listOf(id)) }
fun ids(own tag: String, id: Int): MutableList<Int> {
    val held = Probe(tag, id)
    println("make ${held.tag}")
    return mutableListOf(held.id)
}
fun select(owner: Probe): Unit {
    when (owner.id) {
        in ids("a", 1) -> println("first")
        in ids("b", 2), in ids("c", 3) -> println("second")
        else -> println("else")
    }
    println("after")
}
fun fields(id: Int): Unit {
    val held = bag("held", 3)
    when (id) { in held.ids -> println("field"); else -> println("other") }
    println("end ${id}")
}
fun main(): Unit {
    select(Probe("two", 2))
    fields(3)
    fields(4)
}
"#,
        b"make a\ndrop a\nmake b\ndrop b\nsecond\nafter\ndrop two\nmake held\nfield\nend 3\ndrop held\nmake held\nother\nend 4\ndrop held\n",
    );
}

/// 字段、`inout` 与收窄后的容器都就地借用。
#[test]
fn container_places_are_borrowed_in_place() {
    assert_both_native_entries(
        r#"
class Team(val names: List<String>, val ids: MutableList<Int>) {
    borrow fun has(id: Int): Boolean = when (id) { in ids -> true; else -> false }
    borrow fun named(borrow name: String): Boolean = when (name) { in this.names -> true; else -> false }
}
fun grow(inout xs: MutableList<Int>): Unit { when (2) { !in xs -> xs.add(2); else -> xs.add(9) } }
fun guarded(xs: List<Int>?, x: Int): Int {
    if (xs == null) { return -1 }
    return when (x) { in xs -> 1; else -> 0 }
}
fun <T : Equatable> among(x: T, xs: List<T>): Boolean = when (x) { in xs -> true; else -> false }
fun main(): Unit {
    val team = Team(listOf("ann".clone()), mutableListOf(4))
    println("${team.has(4)} ${team.has(5)} ${team.named("ann")} ${team.named("bob")}")
    when ("ann") { in team.names -> println("team") }
    var xs = mutableListOf(1)
    grow(&xs)
    grow(&xs)
    println("${xs.size} ${xs[1]} ${xs[2]}")
    println("${guarded(null, 1)} ${guarded(listOf(1), 1)} ${guarded(listOf(1), 2)}")
    println("${among(1, listOf(1))} ${among('b', listOf('a'))}")
}
"#,
        b"true false true false\nteam\n3 2 9\n-1 1 0\ntrue false\n",
    );
}
