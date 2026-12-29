//! SPEC-1524：枚举、值类与普通 class 可经顺序容器或 Map 递归；容器是固定大小的 handle，
//! 打断内联布局环（Guide 08、11）。
use super::assert_both_native_entries;

/// 建值、逐 case 读取、借用遍历、整体移动，以及资源载荷的析构次序。
#[test]
fn an_enum_recurses_through_lists_and_maps() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
enum class Json { Null, Num(v: Int), Res(p: P), Items(items: List<Json>), Obj(m: Map<String, Json>) }
fun sum(j: Json): Int = when (j) {
    is Json.Null -> 0
    is Json.Num -> j.v
    is Json.Res -> j.p.n
    is Json.Items -> { var t = 0
        for (x in j.items) { t = t + sum(x) }
        t }
    is Json.Obj -> { var t = 0
        for ((k, v) in j.m) { t = t + sum(v) }
        t }
}
fun take(own j: Json): Int { val r = sum(j)
    println("took")
    return r }
fun main() {
    val j = Json.Items(listOf(Json.Res(P(1)), Json.Null, Json.Obj(mapOf("a" to Json.Res(P(2)), "b" to Json.Num(5)))))
    println("${sum(j)}")
    val k = j
    println("${take(k)}")
    println("end")
}
"#,
        b"8\ntook\n~2\n~1\n8\nend\n",
    );
}

/// 判等按结构比较递归类型。
#[test]
fn recursive_enums_compare_by_structure() {
    assert_both_native_entries(
        r#"enum class L { Num(v: Int), Items(items: List<L>) }
fun nest(n: Int): L = L.Items(listOf(L.Num(1), L.Items(listOf(L.Num(n)))))
fun main() {
    val a = nest(2)
    val b = nest(2)
    val c = nest(3)
    println("${a == b} ${a == c} ${a != c}")
}
"#,
        b"true false true\n",
    );
}

/// 递归点可以位于值类字段、可空元素、可空容器之后，内层类型可以晚于声明登记。
#[test]
fn recursion_passes_through_value_classes_and_nullable_storage() {
    assert_both_native_entries(
        r#"enum class E { Leaf(s: String), Many(xs: List<E?>), Pair(v: V), Opt(xs: List<E>?), OptM(m: Map<String, E>?) }
value class V(val e: List<E>, val n: Int)
value class T(val v: Int, val kids: List<T>)
fun weight(e: E): Int = when (e) {
    is E.Leaf -> 1
    is E.Many -> e.xs.size
    is E.Pair -> { var t = e.v.n
        for (x in e.v.e) { t = t + weight(x) }
        t }
    is E.Opt -> 7
    is E.OptM -> 8
}
fun main() {
    val a = E.Pair(V(listOf<E>(E.Leaf("x"), E.Many(listOf<E?>(null, E.Leaf("y"))), E.Opt(listOf<E>(E.Leaf("z"))), E.OptM(null)), 10))
    println("${weight(a)}")
    val t = T(1, listOf<T>(T(2, listOf<T>())))
    println("${t.kids.size} ${t.kids[0].v}")
}
"#,
        b"28\n1 2\n",
    );
}

/// 普通 class 的树：读字段、下标、遍历，元素逆序析构，父节点先于子节点。
#[test]
fn a_class_tree_is_read_and_destroyed_once() {
    assert_both_native_entries(
        r#"class Node(val name: String, val kids: MutableList<Node>, val m: MutableMap<String, Node>) {
    deinit() { println("~${this.name}") }
}
fun leaf(own name: String): Node = Node(name, mutableListOf<Node>(), mutableMapOf<String, Node>())
fun main() {
    var kids = mutableListOf<Node>(leaf("a"))
    kids.add(leaf("b"))
    var m = mutableMapOf<String, Node>()
    m.put("k", leaf("c"))
    val t = Node("r", kids, m)
    println("${t.kids.size} ${t.kids[1].kids.size} ${t.m.size}")
    println(t.kids[0].name)
    for (k in t.kids) { println(k.name) }
    println("end")
}
"#,
        b"2 0 1\na\na\nb\nend\n~r\n~c\n~b\n~a\n",
    );
}

/// 泛型 class 与两个互相递归的 class 使用同一条规则。
#[test]
fn generic_and_mutually_recursive_classes_are_stored() {
    assert_both_native_entries(
        r#"class G<T>(val v: T, val kids: List<G<T>>)
class A(val bs: List<B>)
class B(val n: Int, val xs: MutableMap<String, A>)
fun main() {
    val g = G<Int>(1, listOf<G<Int>>(G<Int>(2, listOf<G<Int>>())))
    println("${g.kids[0].v} ${g.kids.size}")
    val a = A(listOf<B>(B(4, mutableMapOf<String, A>())))
    for (b in a.bs) { println("${b.n} ${b.xs.size}") }
}
"#,
        b"2 1\n4 0\n",
    );
}

/// 移出、替换元素后，每个值仍只析构一次。
#[test]
fn recursive_elements_are_moved_and_replaced() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
enum class J { Num(p: P), Items(items: MutableList<J>) }
fun main() {
    var xs = mutableListOf<J>(J.Num(P(1)), J.Num(P(2)), J.Items(mutableListOf<J>(J.Num(P(3)), J.Num(P(4)))))
    xs[0] = J.Items(mutableListOf<J>(J.Num(P(5))))
    println("replaced")
    val end = xs.removeLast()
    when (end) {
        is J.Num -> println("num")
        is J.Items -> println("${end.items.size}")
    }
    println("${xs.size}")
}
"#,
        b"~1\nreplaced\n2\n2\n~4\n~3\n~2\n~5\n",
    );
}

/// 递归析构占用调用栈；一万层须能完成。
#[test]
fn deeply_nested_values_are_destroyed() {
    assert_both_native_entries(
        r#"enum class J { Num(v: Int), Items(items: List<J>), Obj(m: Map<String, J>) }
class N(val v: Int, val kids: List<N>)
fun main() {
    var j = J.Num(1)
    var n = N(0, listOf<N>())
    var i = 0
    while (i < 10000) {
        j = if (i % 2 == 0) J.Items(listOf(j)) else J.Obj(mapOf("a" to j))
        n = N(i, listOf(n))
        i = i + 1
    }
    println("${n.v}")
}
"#,
        b"9999\n",
    );
}

/// `V` 的布局经 `List<V?>` 先到达 `V?` 时，`MutableMap<K, V>.remove` 仍返回同一种可空值；
/// 移出的值只析构一次，容器里的 `V?` 元素照常读取。
#[test]
fn a_map_removes_values_that_contain_their_own_nullable_form() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
enum class W { N, C(f: List<W?>), L(v: P) }
value class V(val f: List<V?>, val v: P)
enum class A { N, C(v: P, f: List<B>) }
class B(val v: P, val f: List<A?>)
enum class Q { N, C(f: List<W?>), L(v: P) }
class H(var m: MutableMap<Int, W>)
fun out(inout m: MutableMap<Int, W>): W? { return m.remove(1) }
fun show(own w: W?): Unit {
    when (w) { null -> println("none"); else -> println("some") }
}
fun main() {
    var w = mutableMapOf<Int, W>(1 to W.C(listOf<W?>(null, W.L(P(1)))), 2 to W.L(P(2)))
    show(w.remove(1))
    show(w.remove(1))
    var h = H(mutableMapOf<Int, W>(1 to W.L(P(3))))
    show(h.m.remove(1))
    show(out(&w))
    println("${w.size} ${h.m.size}")
    var v = mutableMapOf<Int, V>(1 to V(listOf<V?>(null), P(4)))
    val z = v.remove(1)
    var a = mutableMapOf<Int, A>(1 to A.C(P(5), listOf(B(P(6), listOf<A?>(null)))))
    val y = a.remove(1)
    var q = mutableMapOf<Int, Q>(1 to Q.C(listOf<W?>(W.L(P(7)))))
    val x = q.remove(1)
    println("end")
}
"#,
        b"some\n~1\nnone\nsome\n~3\nnone\n1 0\nend\n~7\n~6\n~5\n~4\n~2\n",
    );
}
