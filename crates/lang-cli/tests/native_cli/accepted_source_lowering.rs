//! SPEC-1523：前端检查通过的写法须能原生执行；暂不支持的写法给出带位置的结构化诊断，
//! 不报 `InvalidModel`、`MissingFact` 或 deferred codegen facts 一类内部错误。
use super::{
    assert_both_native_entries,
    element_place_internal_errors::{assert_check_rejects, run_single_and_project},
};

/// 中止信息由多段插值拼成：每一段都已消费前一段，中止路径不再传递它；存活对象仍不析构。
#[test]
fn an_abort_message_may_join_several_interpolated_values() {
    let program = r#"class R(val n: Int) { deinit() { println("~${this.n}") } }
fun stop(a: Boolean, b: Boolean, c: Boolean, i: Int) {
    val r = R(1)
    if (a) { error("${a}|${b}|${c}|${i}|${a && b}|x${c}") }
    println("${r.n}")
}
fun swapped(a: Boolean): Int {
    var xs = mutableListOf("p", "q")
    xs.swap(0, 1)
    val s = "${a}${xs[0]}${a}"
    return if (a) error("${s}${a}${xs[1]}${a}") else 3
}
fun main() {
    stop(false, true, false, 3)
    println("${swapped(false)}")
    stop(true, true, false, 3)
}
"#;
    for output in run_single_and_project("run", program) {
        assert_eq!(output.status.code(), Some(134), "{output:?}");
        assert_eq!(output.stdout, b"1\n~1\n3\n", "{output:?}");
        assert!(
            output
                .stderr
                .starts_with(b"abort: true|true|false|3|true|xfalse\n"),
            "{output:?}"
        );
    }
}

/// `?` 的成功值只供读取字段时是临时父对象：读完即析构一次，提前返回的错误值不受影响。
#[test]
fn a_propagated_owner_is_destroyed_after_its_field_is_read() {
    assert_both_native_entries(
        r#"class C(val n: Int, val s: String) { deinit() { println("~${this.n}") } }
fun g(f: Boolean): Result<C, String> = if (f) Ok(C(7, "t")) else Err("bad")
fun direct(f: Boolean): Result<Int, String> { return Ok((g(f)?).n) }
fun bound(f: Boolean): Result<Int, String> {
    val n = (g(f)?).n
    println("read")
    return Ok(n)
}
fun show(r: Result<Int, String>) {
    when (r) { is Ok -> println("${r.success}"); is Err -> println(r.error) }
}
fun main() { show(direct(true)); show(direct(false)); show(bound(true)); show(bound(false)) }
"#,
        b"~7\n7\nbad\n~7\nread\n7\nbad\n",
    );
}

/// 值类临时值的 String 字段借作实参，父对象保留到调用返回。
#[test]
fn a_temporary_value_class_lends_its_text_to_a_call() {
    assert_both_native_entries(
        r#"class R(val n: Int) { deinit() { println("~${this.n}") } }
value class User(val name: String, val r: R)
fun find(i: Int): User? = if (i > 0) User("b", R(i)) else null
fun main() {
    println(User("a", R(1)).name)
    println(find(2)!!.name)
    println("end")
}
"#,
        b"a\n~1\nb\n~2\nend\n",
    );
}

/// 元素作 `when` 主体只读标记：地址求值一次，元素留在容器里，提前离开时借用已归还。
#[test]
fn a_nullable_element_is_a_when_subject_without_moving() {
    assert_both_native_entries(
        r#"class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class E { A, B(n: Int) }
value class V(val s: String, val r: R)
class H(val ys: List<String?>, val vs: MutableList<V?>)
fun mk(): List<R?> = listOf<R?>(R(7), null)
fun at(i: Int): Int { println("i${i}"); return i }
fun early(xs: List<String?>, i: Int): String {
    when (xs[if (i > 5) { return "out" } else { i }]) { null -> return "null"; else -> return "some" }
}
fun main() {
    val ns: List<Int?> = listOf<Int?>(1, null)
    println(when ((ns[at(1)])) { null -> "null"; else -> "some" })
    when (ns[0]) { 1 -> println("one"); null -> println("null"); else -> println("other") }
    val es: Array<E?> = arrayOf<E?>(E.B(3), null, E.A)
    for (i in 0..2) { when (es[i]) { null -> println("null"); is E.B -> println("b"); else -> println("a") } }
    val xs: List<String?> = listOf<String?>("a", null)
    println("${early(xs, 0)} ${early(xs, 1)} ${early(xs, 9)}")
    val rs: MutableList<R?> = mutableListOf<R?>(R(1), null)
    for (i in 0..1) { when (rs[i]) { null -> println("null"); else -> println("r") } }
    val h = H(listOf<String?>(null), mutableListOf<V?>(V("v", R(3))))
    when (h.ys[0]) { null -> println("null"); else -> println("s") }
    when (h.vs[0]) { null -> println("null"); else -> println("v") }
    when (mk()[0]) { null -> println("null"); else -> println("mk") }
    println("end")
}
"#,
        b"i1\nnull\none\nb\nnull\na\nsome null out\nr\nnull\nnull\nv\n~7\nmk\nend\n~3\n~1\n",
    );
}

/// 可空的容器，其元素也可空：`null` 元素取元素自己的类型，而不是外层容器的。
#[test]
fn a_nullable_container_holds_nullable_elements() {
    assert_both_native_entries(
        r#"value class P(val x: Int)
class D(val n: Int) { deinit() { println("~${this.n}") } }
fun pick(b: Boolean): List<Int?>? { if (b) { return null }; return listOf<Int?>(null, 7) }
fun main() {
    val a: List<Int?>? = listOf<Int?>(1, null)
    if (a != null) { println("${a.size} ${a[0] ?: 9} ${a[1] ?: 9}") }
    val b: List<Box<P>?>? = listOf<Box<P>?>(Box(P(1)), null)
    println("${b?.size ?: -1}")
    var c: MutableList<String?>? = mutableListOf<String?>("x", null)
    println("${c?.size ?: -1}")
    c = null
    println("${c?.size ?: -1}")
    val d: Array<D?>? = arrayOf<D?>(D(1), null, D(2))
    println("${d?.size ?: -1} ${pick(true)?.size ?: -1} ${pick(false)?.size ?: -1}")
    val e: List<List<Int?>>? = listOf<List<Int?>>(listOf<Int?>(null, 1))
    println("${e?.size ?: -1}")
}
"#,
        b"2 1 9\n2\n2\n-1\n3 -1 2\n1\n~2\n~1\n",
    );
}

/// 容器元素里的 Map 与 List 字段就地查询：两侧各求值一次，所有者之后仍完整。
#[test]
fn fields_of_elements_are_queried_in_place() {
    assert_both_native_entries(
        r#"class I(val m: Map<String, Int>, val xs: List<Int>)
class H(val m: Map<String, Int>, val xs: List<Int>, val i: I, val s: String) { deinit() { println("~H") } }
fun at(i: Int): Int { println("at"); return i }
fun key(): String { println("key"); return "a" }
fun main() {
    val hs: List<H> = listOf(H(mapOf("a" to 3), listOf(4, 5), I(mapOf("a" to 6), listOf(7)), "s"))
    val q: Map<String, Int> = mapOf("s" to 8)
    println("${hs[at(0)].m[key()] ?: 0}")
    println("${key() in hs[at(0)].m} ${"b" !in hs[0].m} ${hs[0].m.contains("b")}")
    println("${hs[at(0)].xs[at(1)]} ${hs[0].i.xs[0]} ${hs[0].i.m["a"] ?: 0}")
    println("${q[hs[0].s] ?: 0} ${hs[0].s in q} ${hs[0].m[hs[0].s] ?: 0}")
}
"#,
        b"at\nkey\n3\nkey\nat\ntrue true false\nat\nat\n5 7 6\n8 true 0\n~H\n",
    );
}

/// 嵌套顺序容器的内层元素只借用：长度、下标与 `getOrNull` 都不移动内层容器。
#[test]
fn nested_containers_are_read_in_place() {
    assert_both_native_entries(
        r#"class G(val n: Int) { deinit() { println("~${this.n}") } }
fun mk(): List<List<Int>> = listOf(listOf(4, 5))
fun at(i: Int): Int { println("at"); return i }
fun main() {
    val g: List<List<Int>> = listOf(listOf(1), listOf(2, 3))
    println("${g[at(1)].getOrNull(at(0)) ?: -1} ${g[0].getOrNull(5) ?: -1}")
    println("${g[at(1)][at(1)]} ${g[1][g[1].size - 1]} ${g[0].size}")
    val c: List<List<List<Int>>> = listOf(mk())
    println("${c[0][0][1]} ${c[0][0].size} ${c[0][0].getOrNull(9) ?: 7}")
    println("${mk()[0][1]} ${mk()[0].size}")
    val gs: List<List<G>> = listOf(listOf(G(1), G(2)))
    println("${gs[0].size}")
}
"#,
        b"at\nat\n2 -1\nat\nat\n3 3 1\n5 2 7\n5 2\n2\n~2\n~1\n",
    );
}

/// 非 `move` 闭包只借用捕获的 Box，可反复读取载荷，Box 仍由外层析构一次。
#[test]
fn a_borrowing_closure_reads_a_captured_box() {
    assert_both_native_entries(
        r#"class G(val k: Int) { deinit() { println("~${this.k}") } }
value class V(val n: Int)
value class W(val g: G, val k: Int)
enum class E { A, B(n: Int) }
fun main() {
    val x = Box(V(5))
    val f = { x.value.n }
    println("${f()} ${f()} ${x.value.n}")
    val w = Box(W(G(1), 3))
    val g = { w.value.k + x.value.n }
    println("${g()}")
    val whole = { x.value }
    val v = whole()
    println("${v.n}")
    val e = Box(E.B(4))
    val r = { when (e.value) { is E.B -> 1; E.A -> 0 } }
    println("${r()}")
}
"#,
        b"5 5 5\n8\n5\n1\n~1\n",
    );
}

/// `rc.value.name` 作字符串运算的左侧时句柄保留到运算完成；右侧提前离开的出口同样释放它。
#[test]
fn an_rc_payload_operand_is_released_on_every_exit() {
    assert_both_native_entries(
        r#"class O(val name: String)
class G(val name: String) { deinit() { println("~${this.name}") } }
fun join(b: Boolean): String {
    val owner = Rc(O("x"))
    return owner.value.name + (if (b) { return "early" } else { "n" })
}
fun same(b: Boolean): Boolean {
    val l = Rc(O("x"))
    val r = Rc(O("n"))
    return l.value.name == r.value.name + (if (b) { return true } else { "n" })
}
fun shared(): String {
    val owner = Rc(O("x"))
    val again = owner.share()
    return owner.value.name + again.value.name + owner.value.name
}
fun observed(b: Boolean): String {
    val d = Rc(G("g"))
    val r = d.value.name + (if (b) { return "early" } else { "n" })
    println("mid")
    return r
}
fun main() {
    println("${join(true)} ${join(false)} ${same(true)} ${same(false)} ${shared()}")
    println(observed(true))
    println(observed(false))
    for (i in 0..2) {
        val o = Rc(O("l"))
        println(o.value.name + (if (i == 1) { continue } else { "${i}" }))
    }
}
"#,
        b"early xn true false xxx\n~g\nearly\nmid\n~g\ngn\nl0\nl2\n",
    );
}

/// 含 String 的值类与普通 class 一样，可空标量与可空值类字段可以复制出来。
#[test]
fn a_move_only_value_class_copies_its_nullable_fields() {
    assert_both_native_entries(
        r#"class R(val n: Int) { deinit() { println("~${this.n}") } }
value class V(val n: Int)
value class P(val r: R, val name: String, val bit: Int?, val v: V?, val u: Unit?) { fun own(): Int? = this.bit }
fun take(p: P?): Int? { if (p == null) { return null }; return p.bit }
fun lent(borrow p: P): V? = p.v
fun main() {
    val p = P(R(1), "a", 3, V(4), null)
    val b = p.bit
    val v = lent(p)
    println("${b ?: 0} ${v?.n ?: 0} ${p.u == null} ${p.own() ?: 0} ${p.name}")
    println("${take(P(R(2), "b", null, null, null)) ?: 9} ${take(null) ?: 8}")
}
"#,
        b"3 4 true 3 a\n~2\n9 8\n~1\n",
    );
}

/// 容器元素里的字段没有具名来源时，用 L0164 指出位置，而不是在交付阶段才失败。
#[test]
fn unnamed_element_fields_are_rejected_with_a_location() {
    for (read, message) in [
        (
            "\"${mk()[0].n}\"",
            "reading a field of a container element without a named owner",
        ),
        ("mk()[0].s", "borrowing a field of a container element"),
        (
            "\"${mk()[0].m[\"a\"] ?: 0}\"",
            "reading a field of a container element without a named owner",
        ),
        (
            "\"${mk()[0].xs[0]}\"",
            "reading a field of a container element without a named owner",
        ),
        (
            "mk()[0].names[0]",
            "borrowing a field of a container element",
        ),
        (
            "\"${mk()[0].names[0].length}\"",
            "a field of a container element cannot yet be used as a method receiver",
        ),
    ] {
        assert_check_rejects(
            &format!(
                r#"class H(val n: Int, val s: String, val m: Map<String, Int>, val xs: List<Int>, val names: List<String>)
fun mk(): List<H> = listOf(H(1, "s", mapOf("a" to 3), listOf(4), listOf("z")))
fun main() {{
    val hs = mk()
    println({read})
    println("${{hs.size}}")
}}
"#
            ),
            "L0164",
            message,
        );
    }
    // 具名容器的同样读取就地借用（SPEC-1574）。
    assert_both_native_entries(
        "class H(val names: List<String>)\nfun main() { val hs = listOf(H(listOf(\"z\"))); println(hs[0].names[0]); println(\"${hs[0].names[0].length}\") }\n",
        b"z\n1\n",
    );
}

/// ADR-0034 延后函数值的存储：报 L0145 并指向存入处，不显示内部错误。
#[test]
fn storing_a_function_value_is_reported_at_the_construction() {
    for (declaration, body, column) in [
        ("", "val fs = listOf<(Int) -> Int>({ x -> x + 1 })", 14),
        ("", "val fs = listOf(::inc)", 14),
        (
            "",
            "var fs = mutableListOf<(Int) -> Int>(); fs.add(::inc)",
            14,
        ),
        (
            "",
            "val m = mapOf<String, (Int) -> Int>(\"a\" to ::inc)",
            41,
        ),
        ("class Cmd(val run: (Int) -> Int)", "val c = Cmd(::inc)", 13),
        (
            "enum class E { A(f: () -> Int), B }",
            "val e: E = E.A({ 1 })",
            16,
        ),
    ] {
        let program = format!(
            "{declaration}\nfun inc(x: Int): Int = x + 1\nfun main() {{\n    {body}\n    println(\"made\")\n}}\n"
        );
        for output in run_single_and_project("run", &program) {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{body}: {stderr}");
            assert!(stderr.contains("error[L0145]"), "{body}: {stderr}");
            assert!(stderr.contains(&format!(":{column}-")), "{body}: {stderr}");
            assert!(!stderr.contains("lowering failed"), "{body}: {stderr}");
        }
    }
}

/// Guide 10：`b.xs` 被 `borrow val` 借着时，兄弟字段仍可写入、整体替换与就地变异。
#[test]
fn siblings_of_a_borrowed_field_stay_writable() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("~${this.n}") } }
class Inner(val a: List<Int>, var k: Int)
class B(val xs: List<P>, val m: Map<String, Int>, var n: Int, var p: P, val i: Inner, var ys: MutableList<Int>)
fun main() {
    val b = B(listOf(P(1)), mapOf("a" to 7), 3, P(2), Inner(listOf(8), 9), mutableListOf(1))
    borrow val q = b.xs
    borrow val m = b.m
    borrow val r = b.i.a
    b.n = 4
    b.n += 2
    b.p = P(5)
    b.ys.add(6)
    println("${q[0].n} ${m.size} ${r[0]} ${b.n} ${b.p.n} ${b.ys.size}")
}
"#,
        b"~2\n1 1 8 6 5 2\n~5\n~1\n",
    );
}

/// 被借用的字段自身仍不可替换。
#[test]
fn a_borrowed_field_itself_is_not_writable() {
    assert_check_rejects(
        "class B(var xs: List<Int>)\nfun main() {\n    val b = B(listOf(1))\n    borrow val q = b.xs\n    b.xs = listOf(2)\n    println(\"${q[0]}\")\n}\n",
        "L0135",
        "mutation conflicts with an active loan",
    );
}

/// 借着或遍历一个字段时，按下标写兄弟容器字段：旧元素立即析构，借用的内容不变。
#[test]
fn elements_of_a_sibling_field_stay_writable() {
    assert_both_native_entries(
        r#"class P(var n: Int) { deinit() { println("~${this.n}") } }
class T(var v: Int, var p: P, var kids: MutableList<T>)
class B(var xs: MutableList<P>, var ys: MutableList<P>, var ns: MutableList<Int>, var m: MutableMap<Int, P>)
fun main() {
    var t = T(1, P(1), mutableListOf(T(2, P(2), mutableListOf())))
    borrow val q = t.p
    t.kids[0] = T(3, P(3), mutableListOf())
    t.kids[0].v = 4
    t.kids[0].v += 1
    t.kids[0].p = P(5)
    println("${q.n} ${t.kids[0].v} ${t.kids[0].p.n}")
    var b = B(mutableListOf(P(10), P(11)), mutableListOf(P(12)), mutableListOf(0), mutableMapOf(1 to P(13)))
    for (x in b.xs) {
        b.ys[0] = P(x.n + 10)
        b.ns[0] = x.n
        b.ns[0] += 1
        b.m[1] = P(x.n + 20)
        println("${x.n} ${b.ys[0].n} ${b.ns[0]}")
    }
    println("end")
}
"#,
        b"~2\n~3\n1 5 5\n~12\n~13\n10 20 11\n~20\n~30\n11 21 12\nend\n~31\n~21\n~11\n~10\n~5\n~1\n",
    );
}

/// `b.xs.first()` 与 `b.m.requireValue(k)` 的结果只借 `b.xs`、`b.m`，兄弟字段仍可写入。
#[test]
fn siblings_of_a_borrowed_result_source_stay_writable() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
class P(val n: Int) { deinit() { println("~${this.n}") } }
class B(var xs: MutableList<P>, var n: Int, var p: P, var ys: MutableList<P>, var m: MutableMap<String, P>)
fun drain(inout xs: MutableList<P>): Unit { xs.clear() }
fun make(): B = B(mutableListOf(P(1)), 0, P(2), mutableListOf(P(3)), mutableMapOf("a" to P(4)))
fun main() {
    var b = make()
    borrow val q = b.xs.first()
    b.n = 3
    b.n += 1
    b.p = P(7)
    b.ys.add(P(8))
    b.ys[0] = P(9)
    drain(&b.ys)
    borrow val r = b.m.requireValue("a")
    println("${b.n}")
    b.n = r.n
    b.p = P(10)
    println("${q.n} ${r.n} ${b.n} ${b.ys.size}")
}
"#,
        b"~2\n~3\n~8\n~9\n4\n~7\n1 4 4 0\n~4\n~10\n~1\n",
    );
}

/// 借用结果的来源字段自身、整个对象，以及被遍历容器的元素仍不可写。
#[test]
fn a_borrowed_result_source_itself_is_not_writable() {
    for write in [
        "b.xs.clear()",
        "b.xs[0] = P(3)",
        "b.xs = mutableListOf<P>()",
        "b = B(mutableListOf(P(3)), 1)",
    ] {
        let program = format!(
            "import koven.algorithms.*\nclass P(val n: Int)\nclass B(var xs: MutableList<P>, var n: Int)\nfun main() {{\n    var b = B(mutableListOf(P(1)), 1)\n    borrow val q = b.xs.first()\n    {write}\n    println(\"${{q.n}}\")\n}}\n"
        );
        assert_check_rejects(&program, "L0135", "conflicts with an active loan");
    }
}

/// 下标求值期间接收者一直被借着：读同一容器、写兄弟字段都合法，写接收者自身报 L0135。
#[test]
fn an_index_may_write_siblings_but_not_its_receiver() {
    let program = r#"class H(var xs: MutableList<Int>, var ys: MutableList<Int>, var g: MutableList<MutableList<Int>>, var n: Int)
fun empty(inout xs: MutableList<Int>): Int { xs.clear(); return 0 }
fun wipe(inout g: MutableList<MutableList<Int>>): Int { g.clear(); return 0 }
fun last(b: Boolean): Int {
    var h = H(mutableListOf(1, 2), mutableListOf(3), mutableListOf(mutableListOf(4)), 0)
    return h.xs[if (b) { h.xs.clear(); return h.xs.size } else { h.xs.size - 1 }]
}
fun main() {
    var h = H(mutableListOf(1, 2), mutableListOf(3), mutableListOf(mutableListOf(4, 5)), 0)
    println("${h.xs[if (h.n == 0) { h.ys.clear(); h.n = 1; h.n } else { 0 }]} ${h.ys.size}")
    println("${h.g[0][if (h.n == 1) { h.xs[0] = 9; h.n = 0; 1 } else { 0 }]} ${h.xs[h.n]}")
    println("${h.xs.getOrNull(if (h.n == 0) { h.ys.add(6); 1 } else { 0 }) ?: 8}")
    println("${h.g[0][h.g[0].size - 1]} ${h.g[0][empty(&h.ys)]} ${last(true)} ${last(false)}")
    var g = mutableListOf(mutableListOf(1, 2), mutableListOf(0))
    println("${g[0][g[1][0]]} ${INDEX}")
}
"#;
    assert_both_native_entries(
        &program.replace("INDEX", "g[0][g.size - 1]"),
        b"2 0\n5 9\n2\n5 4 0 2\n1 2\n",
    );
    for index in [
        "g[0][wipe(&g)]",
        "h.g[0][wipe(&h.g)]",
        "h.xs[if (h.n == 0) { h.xs.clear(); 0 } else { 0 }]",
    ] {
        assert_check_rejects(
            &program.replace("INDEX", index),
            "L0135",
            "new loan conflicts with an active loan",
        );
    }
}
