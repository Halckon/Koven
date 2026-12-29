//! SPEC-1560：一个程序里 `V?` 只有一种布局。`MutableMap<K, V>.remove` 的结果与形参、元素、
//! 字段、返回值用同一布局，判空写法不因程序里另有 `remove` 而改变结果。
use super::assert_both_native_entries;

/// 两种独占内联值：带载荷的枚举与含资源的值类。`op` 使 `V?` 同时成为 `remove` 的结果。
const VALUES: [(&str, &str); 2] = [
    ("enum class V { N, C(p: P) }", "V.C(P(@))"),
    ("value class V(val p: P, val s: String)", "V(P(@), \"s@\")"),
];

/// 用两种 `V` 各编译一次：`#n` 展开为载荷编号 `n` 的构造式。
fn assert_for_each_value(body: &str, expected: &[u8]) {
    for (declaration, make) in VALUES {
        let mut source = format!(
            r#"class P(val n: Int) {{ deinit() {{ println("~${{this.n}}") }} }}
{declaration}
fun op(): Unit {{ var m = mutableMapOf<Int, V>()
    m[1] = #1
    m[2] = #2
    m.remove(1)
    m.remove(9)
    println("op") }}
{body}"#
        );
        for n in 1..=9 {
            source = source.replace(&format!("#{n}"), &make.replace('@', &n.to_string()));
        }
        assert_both_native_entries(&source, expected);
    }
}

#[test]
fn parameters_and_returns_are_tested_beside_remove() {
    assert_for_each_value(
        r#"fun w(x: V?): Unit { when (x) { null -> println("null"); else -> println("v") } }
fun i(x: V?): Unit { if (x == null) { println("null") } else { println("v") } }
fun g(k: Int): V? = if (k == 0) null else #3
fun main(): Unit { op()
    w(null)
    w(#4)
    i(null)
    i(#5)
    w(g(0))
    w(g(1))
    val x = g(1)
    if (x != null) { println("local") }
    println("end") }
"#,
        b"~1\nop\n~2\nnull\nv\n~4\nnull\nv\n~5\nnull\nv\n~3\nlocal\nend\n~3\n",
    );
}

#[test]
fn elements_and_fields_are_tested_beside_remove() {
    assert_for_each_value(
        r#"class H(val v: V?)
fun f(h: H): Unit { if (h.v == null) { println("null") } else { println("v") }
    when (h.v) { null -> println("null"); else -> println("v") } }
fun main(): Unit { op()
    val xs = listOf<V?>(null, #3, #4)
    for (x in xs) { when (x) { null -> println("null"); else -> println("v") } }
    for (x in xs) { if (x == null) { println("null") } else { println("v") } }
    when (xs[0]) { null -> println("null"); else -> println("v") }
    when (xs[1]) { null -> println("null"); else -> println("v") }
    if (xs[2] != null) { println("v") }
    println("fields")
    f(H(null))
    f(H(#5))
    println("end") }
"#,
        b"~1\nop\n~2\nnull\nv\nv\nnull\nv\nv\nnull\nv\nv\nfields\nnull\nnull\nv\nv\n~5\nend\n~4\n~3\n",
    );
}

/// `remove` 的结果本身：判空、Elvis、`!!`、存入 `List<V?>` 与跨函数返回，每个载荷只析构一次。
#[test]
fn a_removed_value_is_delivered_like_any_nullable() {
    assert_for_each_value(
        r#"fun take(inout m: MutableMap<Int, V>, k: Int): V? = m.remove(k)
fun w(x: V?): Unit { when (x) { null -> println("null"); else -> println("v") } }
fun main(): Unit { op()
    var m = mutableMapOf<Int, V>()
    m[3] = #3
    m[4] = #4
    m[5] = #5
    m[6] = #6
    val r = m.remove(3)
    if (r != null) { println("hit") }
    val gone = r == null
    println("${gone}")
    w(take(&m, 3))
    w(take(&m, 4))
    val e = m.remove(4) ?: #7
    println("elvis")
    val b = m.remove(5)!!
    println("bang")
    var xs = mutableListOf<V?>()
    xs.add(m.remove(6))
    xs.add(m.remove(6))
    for (x in xs) { w(x) }
    println("${m.size}") }
"#,
        b"~1\nop\n~2\nhit\nfalse\nnull\nv\n~4\nelvis\nbang\nv\nnull\n0\n~6\n~5\n~7\n~3\n",
    );
}

/// 循环直接遍历临时容器：元素借自循环持有的容器，`if` 与 `when` 判空一致。
#[test]
fn elements_of_a_temporary_source_are_tested() {
    assert_for_each_value(
        r#"fun main(): Unit { op()
    for (x in listOf<V?>(null, #3)) { if (x == null) { println("null") } else { println("v") } }
    for (x in listOf<V?>(#4, null)) { if (x != null) { println("v") } }
    for (x in listOf<V?>(null, #5)) { when (x) { null -> println("null"); else -> println("v") } }
    println("end") }
"#,
        b"~1\nop\n~2\nnull\nv\n~3\nv\n~4\nnull\nv\n~5\nend\n",
    );
}

/// 旧降级路径不会把 `null` 与 `v` 装入可空元素；构造在循环来源或同一函数的其他位置都改走 Refine。
#[test]
fn a_nullable_construction_never_reaches_the_older_loop_route() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    for (x in listOf<Int?>(null, 1)) { println("a") }
    val xs = listOf<Boolean?>(true, null)
    for (y in listOf(1)) { println("b") }
    for (x in xs) { if (x == null) { println("null") } else { println("v") } }
    println("end") }
"#,
        b"a\na\nb\nv\nnull\nend\n",
    );
}

/// 递归载荷先经 `List<W?>` 到达 `W?`，再由 `remove` 交付；容器的可空结果使用空指针布局。
#[test]
fn recursive_and_container_values_share_one_layout() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
enum class W { N(p: P), C(f: List<W?>) }
fun depth(x: W?): Int = when (x) { null -> 0; else -> 1 }
fun walk(w: W): Unit { when (w) {
        is W.N -> println("n${w.p.n}")
        is W.C -> { for (x in w.f) { when (x) { null -> println("null"); else -> println("v") } } } } }
fun size(x: List<P>?): Unit { when (x) { null -> println("none"); else -> println("some") } }
fun main(): Unit {
    var m = mutableMapOf<Int, W>()
    m[1] = W.C(listOf<W?>(null, W.N(P(1)), W.N(P(2))))
    m[2] = W.N(P(3))
    walk(m.remove(1)!!)
    println("${depth(m.remove(1))} ${depth(m.remove(2))}")
    var ls = mutableMapOf<Int, List<P>>()
    ls[1] = listOf<P>(P(4), P(5))
    ls[2] = listOf<P>()
    size(ls.remove(1))
    size(ls.remove(1))
    size(ls.remove(2))
    println("end") }
"#,
        b"null\nv\nv\n~2\n~1\n~3\n0 1\nsome\n~5\n~4\nnone\nsome\nend\n",
    );
}

/// 两侧都缺值时相等，不读取载荷；`remove` 的结果可直接作枚举 `when` 主体。
#[test]
fn removed_values_compare_by_presence_then_payload() {
    assert_both_native_entries(
        r#"enum class W { N, C(s: String) }
fun row(k: Int): MutableList<W?> { var m = mutableMapOf<Int, W>()
    m[1] = W.C("a")
    var xs = mutableListOf<W?>()
    xs.add(m.remove(k))
    xs.add(m.remove(k))
    return xs }
fun main(): Unit {
    println("${row(1) == row(1)} ${row(1) == row(2)} ${row(2) == row(3)}")
    var m = mutableMapOf<Int, W>()
    m[1] = W.C("a")
    when (m.remove(1)) { null -> println("null"); else -> println("v") }
    when (m.remove(1)) { null -> println("null"); else -> println("v") } }
"#,
        b"true false true\nv\nnull\n",
    );
}
