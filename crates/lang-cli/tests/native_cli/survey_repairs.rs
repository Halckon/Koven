//! V1 真实程序复写暴露的四组缺口：`inout` 容器遍历、Map 解构遍历、可空值类收窄与 `inout List` 下标读取。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

/// Guide 12：`List` 不可写，但 `inout` 形参仍可按下标读取；读取只借用到该次运算结束，之后可整体替换。
#[test]
fn an_inout_list_is_read_by_index() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
value class V(val n: Int, val s: String)
enum class E { A, B }
fun num(p: P): Int = p.n
fun at(): Int { println("at"); return 1 }
fun ints(inout xs: List<Int>): Int {
    var total = 0
    var i = 0
    while (i < xs.size) { total = total + xs[i]
        i = i + 1 }
    return total + xs[at()]
}
fun rewritten(inout xs: List<Int>): Int = xs[if (xs.size > 1) { xs = listOf(7); 0 } else 0]
fun early(inout xs: List<Int>, b: Boolean): Int { val n = xs[if (b) return 9 else 0]
    return n }
fun owned(inout xs: List<P>): Unit {
    println("${xs[0].n}${num(xs[1])}")
    xs = listOf(P(3))
    println("${num(xs[0])}")
}
fun rest(inout names: List<String>, inout grid: List<List<Int>>, inout vs: List<V>, inout es: List<E>): Unit {
    println(names[0])
    println("${names[0] == names[1]}${grid[0] == grid[1]}${grid[1][0]}${grid[1].size}")
    for (x in grid[1]) { println("${x}") }
    println(vs[0].s)
    when (es[1]) { E.A -> println("A"); E.B -> println("B") }
}
fun main() {
    var a = listOf(1, 2)
    println("${ints(&a)}")
    println("${early(&a, true)}${early(&a, false)}")
    println("${rewritten(&a)}${a.size}")
    var ps = listOf(P(1), P(2))
    owned(&ps)
    var names = listOf("x", "y")
    var grid = listOf(listOf(4), listOf(5, 6))
    var vs = listOf(V(1, "s"))
    var es = listOf(E.A, E.B)
    rest(&names, &grid, &vs, &es)
    println("end")
}
"#,
        b"at\n5\n91\n71\n12\n~2\n~1\n3\nx\nfalsefalse52\n5\n6\ns\nB\nend\n~3\n",
    );
}

/// 越界照常中止，不因共享再借用而改变。
#[test]
fn an_inout_list_index_is_still_bounds_checked() {
    for output in run_single_and_project(
        "run",
        "fun f(inout xs: List<Int>): Int = xs[2]\nfun main() { var a = listOf(1, 2); println(\"${f(&a)}\") }\n",
    ) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(
            stderr.contains("index 2 out of bounds for size 2"),
            "{stderr}"
        );
    }
}

/// SPEC-1520：`inout` 根、`inout` 对象的字段与三种顺序容器都可直接遍历。
#[test]
fn inout_containers_are_iterated_in_place() {
    for (kind, factory) in [
        ("MutableList", "mutableListOf"),
        ("List", "listOf"),
        ("Array", "arrayOf"),
    ] {
        assert_both_native_entries(
            &format!(
                r#"class Holder(var items: {kind}<Int>)
fun sum(inout items: {kind}<Int>): Int {{
    var total = 0
    for (n in items) {{ total = total + n }}
    return total
}}
fun held(inout h: Holder): Int {{
    var total = 0
    for (n in h.items) {{ total = total + n }}
    return total
}}
fun main() {{
    var items = {factory}(1, 2)
    println("${{sum(&items)}}")
    var h = Holder({factory}(3, 4))
    println("${{held(&h)}}")
}}
"#
            ),
            b"3\n7\n",
        );
    }
}

/// Map 的解构遍历：`inout` 根、对象字段与借用别名，值为普通 class 时只借用，不提前析构。
#[test]
fn maps_of_owned_values_are_destructured_through_every_borrowed_source() {
    assert_both_native_entries(
        r#"class Price(val text: String) { deinit() { println("~${this.text}") } }
class Book(val env: MutableMap<String, Price>)
fun root(inout env: MutableMap<String, Price>): Unit { for ((slot, price) in env) { println(slot + price.text) } }
fun field(b: Book): Unit { for ((slot, price) in b.env) { println(slot + price.text) } }
fun alias(b: Book): Unit { borrow val env = b.env
    for ((slot, price) in env) { println(slot + price.text) } }
fun held(inout b: Book): Unit { for ((slot, price) in b.env) { println(slot + price.text) } }
fun main() {
    var env: MutableMap<String, Price> = mutableMapOf()
    env["AAPL"] = Price("12")
    root(&env)
    var book = Book(env)
    field(book)
    alias(book)
    held(&book)
    println("end")
}
"#,
        b"AAPL12\nAAPL12\nAAPL12\nAAPL12\nend\n~12\n",
    );
}

/// 带 `String` 的值类判空后直接读字段：来源为通道、函数结果、字面量与形参。
#[test]
fn a_nullable_value_class_is_read_after_every_null_test() {
    assert_both_native_entries(
        r#"import koven.concurrent.*
value class Task(val id: Int, val line: String)
fun make(k: Int): Task? = if (k == 0) null else Task(k, "made")
fun show(t: Task?): Unit { if (t != null) println(t.line) }
fun main() {
    val (sender, receiver) = channel<Task>()
    sender.send(Task(1, "sent"))
    sender.send(Task(2, "again"))
    val first = receiver.receive()
    if (first != null) println("${first.id}" + first.line)
    val second = receiver.receive()
    when (second) { null -> println("closed"); else -> println(second.line) }
    val direct: Task? = Task(3, "direct")
    if (direct != null) println(direct.line)
    val made = make(4)
    if (made == null) return
    println("${made.id}" + made.line)
    show(Task(5, "shown"))
    show(null)
}
"#,
        b"1sent\nagain\ndirect\n4made\nshown\n",
    );
}
