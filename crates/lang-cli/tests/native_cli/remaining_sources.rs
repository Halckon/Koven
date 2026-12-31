//! SPEC-1568：剩余来源与写入位置——临时对象的字段、元素内的容器、下标中的 `?`、块内借用绑定、
//! 只读捕获另一个闭包，以及可复制枚举载荷的借用。每例都跑单文件与项目两个入口。
use super::*;

const P: &str = "class P(val n: Int) { deinit() { println(\"~${this.n}\") } }
fun mk(own p: P): () -> Int = move { p.n }
";

/// 声明函数、函数值与 `if` 结果的标量字段直接调用方法；父对象只求值一次，读出字段后析构。
#[test]
fn a_temporary_field_calls_a_method() {
    assert_both_native_entries(
        r#"class I(val q: Int) { deinit() { println("i${q}") } }
class D(val n: Int, val b: Boolean, val c: Char, val l: Long, val d: Double, val i: I, val o: Int?) {
    deinit() { println("d${n}") } }
fun mk(n: Int): D {
    println("mk")
    return D(n, true, if (n > 4) 'x' else 'y', 7L, 1.5, I(n), n) }
fun t1(): Unit {
    println(mk(4).n.toString())
    println(mk(4).i.q.toString())
}
fun t2(): Unit {
    println((mk(4)).b.toString())
    println(mk(5).c.toString())
    println(mk(4).l.toString())
    println(mk(4).d.toString())
}
fun t3(): Unit {
    println((if (mk(1).b) mk(2) else mk(3)).n.toString())
}
fun t4(): Unit {
    val f: (Int) -> D = { k -> mk(k) }
    println(f(6).n.toString() + "!")
    println("end")
}
fun t5(): Unit {
    for (i in 0..<3) { if (i == 1) continue; println(mk(i).n.toString()) }
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
}
"#,
        b"mk\nd4\ni4\n4\nmk\nd4\ni4\n4\nmk\nd4\ni4\ntrue\nmk\nd5\ni5\nx\nmk\nd4\ni4\n7\nmk\nd4\ni4\n1.5\nmk\nd1\ni1\nmk\nd2\ni2\n2\nmk\nd6\ni6\n6!\nend\nmk\nd0\ni0\n0\nmk\nd2\ni2\n2\n",
    );
}

/// `g[1].add(x)`、`g[1][0] = x`、`ms[0].put(k, v)`：写入就地生效，下标只求值一次；同容器另一常量下标可在遍历中写。
#[test]
fn a_container_inside_an_element_is_written_in_place() {
    assert_both_native_entries(
        r#"class P(var n: Int) { deinit() { println("d${n}") } }
class H(val xs: MutableList<Int>, val m: MutableMap<String, Int>, val g: MutableList<MutableList<Int>>, val a: Array<Int>) { deinit() { println("H") }
  inout fun put(i: Int): Unit { this.g[i].add(i); this.g[i][0] = 9; this.g[i][0] += 1 } }
fun h(): H = H(mutableListOf(1), mutableMapOf("a" to 1), mutableListOf(mutableListOf(1), mutableListOf(2)), arrayOf(1, 2))
fun ix(n: Int): Int { println("ix${n}"); return n }
fun rr(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun par(inout g: MutableList<MutableList<Int>>, i: Int): Unit { g[i].add(5); g[i][0] = 7; g[i][0] += 2; g[i].removeAt(1) }
fun parit(inout g: MutableList<MutableList<Int>>): Unit { for (x in g[0]) { g[1].add(x) } }
fun q(g0: Int): Result<Int, String> { val p = P(77); val g = mutableListOf(mutableListOf(P(1)), mutableListOf(P(2))); g[ix(0)].add(P(rr(g0 > 0)? + 10)); g[rr(g0 > 1)?].add(P(3)); g[1][rr(g0 > 2)? - 1] = P(4); return Ok(g[1].size) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun t1(): Unit {
    val g = mutableListOf(mutableListOf(3, 1, 2))
    g[0].removeAt(0)
    g[0].removeFirst()
    g[0].insertAt(0, 8)
    println("${g[0].removeLast()} ${g[0][0]}")
    g[0].clear()
    println("${g[0].size}")
}
fun t2(): Unit {
    val g = mutableListOf(mutableListOf(3, 1, 2))
    g[0].swap(0, 2)
    println("${g[0][0]}")
}
fun t3(): Unit {
    val g = arrayOf(mutableListOf(3, 1, 2))
    g[0].add(5)
    g[0][ix(3)] = ix(6)
    println("${g[0][3]}")
}
fun t4(): Unit {
    val g = arrayOf(arrayOf(3, 1, 2))
    g[0][1] = 5
    g[0][1] += 5
    g[0].swap(0, 1)
    println("${g[0][0]}")
}
fun t5(): Unit {
    val g = mutableListOf(mutableListOf(mutableListOf(1)))
    g[0][0].add(2)
    g[0][0][1] = 4
    g[0].add(mutableListOf(9))
    println("${g[0][0][1]} ${g[0].size}")
}
fun t6(): Unit {
    var k = h()
    k.g[0].add(3)
    k.g[ix(1)][ix(0)] = ix(5)
    println("${k.g[0].size} ${k.g[1][0]}")
}
fun t7(): Unit {
    var k = h()
    k.put(1)
    println("${k.g[1][0]} ${k.g[1].size}")
}
fun t8(): Unit {
    var g = mutableListOf(mutableListOf(1), mutableListOf(2))
    par(&g, 1)
    println("${g[1][0]} ${g[1].size}")
}
fun t9(): Unit {
    var g = mutableListOf(mutableListOf(1), mutableListOf(2))
    parit(&g)
    println("${g[1].size}")
}
fun t10(): Unit {
    val ms = mutableListOf(mutableMapOf(1 to 1))
    val r = ms[ix(0)].remove(ix(1))
    println("${r ?: 0} ${ms[0].size}")
}
fun t11(): Unit {
    var g = mutableListOf(mutableListOf(1))
    var i = 0
    while (i < 5) { g[0].add(i); if (i == 2) { g.add(mutableListOf(i)); break }; i += 1 }
    println("${g[0].size} ${g[1][0]}")
}
fun t12(): Unit {
    val g: MutableList<MutableList<Int>>? = mutableListOf(mutableListOf(1))
    if (g != null) { g[0].add(3); println("${g[0].size}") }
}
fun t13(): Unit {
    val g = mutableListOf(mutableListOf(1))
    g[0].add(g.size)
    g[0].add(g[0].size)
    println("${g[0][1]} ${g[0][2]}")
}
fun t14(): Unit {
    val ms = mutableListOf(mutableMapOf("a" to 1), mutableMapOf("b" to 2))
    for ((k, v) in ms[0]) { ms[1].put(k.clone(), v) }
    println("${ms[1].size}")
}
fun t15(): Unit {
    val g = mutableListOf(mutableListOf(1), mutableListOf(2))
    for (x in g[0]) { g[1].add(x + 4) }
    println("${g[1].size} ${g[1][1]}")
}
fun t16(): Unit {
    val ms = mutableListOf(mutableMapOf("a" to 1))
    ms[0].put("b", 2)
    ms[0]["c"] = 3
    ms[0]["a"] = 9
    println("${ms[0].size} ${ms[0].remove("a") ?: 0}")
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
    t12()
    t13()
    t14()
    t15()
    t16()
}
"#,
        b"2 8\n0\n2\nix3\nix6\n6\n10\n4 2\nix1\nix0\nix5\n2 5\nH\n10 2\nH\n9 1\n2\nix0\nix1\n1 0\n4 2\n2\n1 2\n2\n2 5\n3 9\n",
    );
    assert_both_native_entries(
        r#"class P(var n: Int) { deinit() { println("d${n}") } }
class H(val xs: MutableList<Int>, val m: MutableMap<String, Int>, val g: MutableList<MutableList<Int>>, val a: Array<Int>) { deinit() { println("H") }
  inout fun put(i: Int): Unit { this.g[i].add(i); this.g[i][0] = 9; this.g[i][0] += 1 } }
fun h(): H = H(mutableListOf(1), mutableMapOf("a" to 1), mutableListOf(mutableListOf(1), mutableListOf(2)), arrayOf(1, 2))
fun ix(n: Int): Int { println("ix${n}"); return n }
fun rr(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun par(inout g: MutableList<MutableList<Int>>, i: Int): Unit { g[i].add(5); g[i][0] = 7; g[i][0] += 2; g[i].removeAt(1) }
fun parit(inout g: MutableList<MutableList<Int>>): Unit { for (x in g[0]) { g[1].add(x) } }
fun q(g0: Int): Result<Int, String> { val p = P(77); val g = mutableListOf(mutableListOf(P(1)), mutableListOf(P(2))); g[ix(0)].add(P(rr(g0 > 0)? + 10)); g[rr(g0 > 1)?].add(P(3)); g[1][rr(g0 > 2)? - 1] = P(4); return Ok(g[1].size) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun t1(): Unit {
    println(s(q(0)))
    println(s(q(1)))
    println(s(q(2)))
    println(s(q(3)))
}
fun t2(): Unit {
    val ms = mutableListOf(mutableMapOf("a" to P(1)))
    ms[0]["a"] = P(2)
    ms[0].put("b", P(3))
    ms[0].remove("b")
    println("end")
}
fun t3(): Unit {
    val gs = mutableListOf(mutableListOf("a"))
    gs[0].add("b" + gs.size.toString())
    gs[0][0] = gs[0][1].clone()
    println(gs[0][0])
}
fun t4(): Unit {
    val g = mutableListOf(mutableListOf<P>())
    (g[0]).add(P(1))
    g[(0)].insertAt(0, P(2))
    println("${g[0][0].n}")
    g[0][1].n = 5
}
fun t5(): Unit {
    val g = mutableListOf(mutableListOf(1), mutableListOf(2))
    g[0].add(g[1].removeLast())
    println("${g[0].size}")
}
fun t6(): Unit {
    val g = mutableListOf(mutableListOf(1), mutableListOf(2))
    g[0][g[1].removeLast() - 2] = 7
    println("${g[0][0]}")
}
fun t7(): Unit {
    val g = mutableListOf(mutableListOf(P(1)), mutableListOf(P(2)))
    g[0].add(g[1].removeLast())
    println("${g[0].size}")
    g[0].removeLast()
    println("r")
    g[0].clear()
    println("c")
}
fun t8(): Unit {
    val g = mutableListOf(mutableListOf(P(1)), mutableListOf(P(2)))
    for (p in g[0]) { if (p.n == 1) { g[1].add(P(8)); continue }; g[1][0] = P(9); break }
    println("e")
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
}
"#,
        b"ix0\nd2\nd1\nd77\nno\nix0\nd2\nd11\nd1\nd77\nno\nix0\nd3\nd2\nd11\nd1\nd77\nno\nix0\nd2\nd3\nd4\nd11\nd1\nd77\nok2\nd1\nd3\nend\nd2\nb1\n2\nd5\nd2\n2\n7\n2\nd2\nr\nd1\nc\ne\nd8\nd2\nd1\n",
    );
}

/// 下标中的 `?`：失败时先归还为求下标借用的字段，再按登记析构，成功时继续读取元素。
#[test]
fn a_question_mark_in_an_index_returns_early() {
    assert_both_native_entries(
        r#"import koven.text.*
class P(val n: Int, val s: String) { deinit() { println("d${n}") } }
class H(val names: List<String>, val ps: List<P>, val g: List<List<String>>) { deinit() { println("H") }
  fun me(b: Int): Result<Int, String> { println(this.names[ix(b)?]); return Ok(this.ps[ix(b)?].n) } }
fun h(): H = H(listOf("a", "b"), listOf(P(1, "p1"), P(2, "p2")), listOf(listOf("x", "y"), listOf("z", "w")))
fun ix(b: Int): Result<Int, String> { println("ix${b}"); return if (b >= 0) Ok(b) else Err("no") }
fun two(p: P, s: String): Unit { println(s + p.s) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun e1(b: Int): Result<Int, String> { val h = h(); println(h.names[ix(b)?]); return Ok(1) }
fun e2(b: Int): Result<Int, String> { val xs = h().ps.size; val h = h(); val q = P(9, "q"); println(h.ps[ix(b)?].s); return Ok(h.ps[ix(b)?].n) }
fun e3(h: H, b: Int): Result<Int, String> { two(h.ps[ix(b)?], h.names[ix(b)?]); return Ok(h.g[ix(b)?][ix(b)?].length) }
fun e4(b: Int): Result<Int, String> { val xs = listOf(P(1, "u"), P(2, "v")); println(xs[ix(b)?].s); println(xs[ix(1)?].s + xs[ix(b)?].s); return Ok(xs[ix(b)?].n + 1) }
fun e5(b: Int): Result<Int, String> { for (i in 0..<3) { val h = h(); if (i == 0) continue; println(h.names[ix(b)?] + "!"); two(P(5, "t"), h.names[ix(b)?]); break }; return Ok(0) }
fun e6(b: Int): Result<Int, String> { val h = h(); val n = "k" + h.names[ix(b)?] + h.ps[ix(b)?].s; println(n); if (h.names[ix(b)?] == "b") return Ok(5); return Ok(n.length) }
fun e7(b: Int): Result<Int, String> { val h = h(); println("${h.names[ix(b)?]}-${h.ps[ix(b)?].s}"); val c = h.names[ix(b)?].clone(); println(c); return Ok(h.names[ix(b)?].length) }
fun t1(): Unit {
    println(s(e1(1)))
    println(s(e1(-1)))
}
fun t2(): Unit {
    println(s(e2(1)))
    println(s(e2(-1)))
}
fun t3(): Unit {
    val h = h()
    println(s(e3(h, 1)))
    println(s(e3(h, -1)))
}
fun t4(): Unit {
    println(s(e4(1)))
    println(s(e4(-1)))
}
fun t5(): Unit {
    println(s(e5(1)))
    println(s(e5(-1)))
}
fun t6(): Unit {
    println(s(e6(1)))
    println(s(e6(0)))
    println(s(e6(-1)))
}
fun t7(): Unit {
    println(s(e7(1)))
    println(s(e7(-1)))
}
fun t8(): Unit {
    val h = h()
    println(s(h.me(1)))
    println(s(h.me(-1)))
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
}
"#,
        b"ix1\nb\nH\nd2\nd1\nok1\nix-1\nH\nd2\nd1\nno\nH\nd2\nd1\nix1\np2\nix1\nd9\nH\nd2\nd1\nok2\nH\nd2\nd1\nix-1\nd9\nH\nd2\nd1\nno\nix1\nix1\nbp2\nix1\nix1\nok1\nix-1\nno\nH\nd2\nd1\nix1\nv\nix1\nix1\nvv\nix1\nd2\nd1\nok3\nix-1\nd2\nd1\nno\nH\nd2\nd1\nix1\nb!\nix1\nbt\nd5\nH\nd2\nd1\nok0\nH\nd2\nd1\nix-1\nH\nd2\nd1\nno\nix1\nix1\nkbp2\nix1\nH\nd2\nd1\nok5\nix0\nix0\nkap1\nix0\nH\nd2\nd1\nok4\nix-1\nH\nd2\nd1\nno\nix1\nix1\nb-p2\nix1\nb\nix1\nH\nd2\nd1\nok1\nix-1\nH\nd2\nd1\nno\nix1\nb\nix1\nok2\nix-1\nno\nH\nd2\nd1\n",
    );
}

/// 返回借用的调用与 Map 别名的 `requireValue` 可在分支、循环与 `when` 中绑定，也可与无关的控制流同处一个函数。
#[test]
fn a_borrowing_result_binds_inside_a_block() {
    assert_both_native_entries(
        r#"import koven.algorithms.first
class I(val name: String, val k: Int) { deinit() { println("~" + this.name) }
  fun nm(): borrow String from this = this.name }
class H(val item: I, val m: Map<String, I>, val xs: List<I>) { fun it(): borrow I from this = this.item }
fun h(): H = H(I("x", 3), mapOf("a" to I("m", 4)), listOf(I("l", 5)))
fun pick(borrow h: H): borrow I from h = h.item
fun rr(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun t1(): Unit {
    val h = h()
    if (h.xs.size > 0) { println("c") }
    borrow val i = h.it()
    println(i.name)
}
fun t2(): Unit {
    val h = h()
    val c = h.xs.size > 0
    borrow val i = h.it()
    if (c) { println(i.name) }
}
fun t3(): Unit {
    val h = h()
    val c = h.xs.size > 0
    if (c) { borrow val i = h.it(); println(i.name) }
}
fun t4(): Unit {
    val h = h()
    for (q in 0..<2) { borrow val i = h.it(); println(i.name) }
}
fun t5(): Unit {
    val h = h()
    while (h.xs.size > 0) { borrow val i = h.it(); println(i.name); break }
}
fun t6(): Unit {
    val h = h()
    val c = true
    if (c) { borrow val i = pick(h); println(i.name) }
}
fun t7(): Unit {
    val h = h()
    val c = true
    if (c) { borrow val i = h.m.requireValue("a"); println(i.name) }
}
fun t8(): Unit {
    val h = h()
    val c = true
    if (c) { borrow val i = h.xs.first(); println(i.name) }
}
fun t9(): Unit {
    val m = mapOf("a" to I("m", 4))
    borrow val j = m
    borrow val i = j.requireValue("a")
    println(i.name)
}
fun t10(): Unit {
    val m = mapOf("a" to I("m", 4))
    val c = true
    if (c) { borrow val j = m; borrow val i = j.requireValue("a"); println(i.name) }
}
fun t11(): Unit {
    val h = h()
    val c = true
    if (c) { borrow val j = h; borrow val i = j.it(); println(i.name) }
}
fun t12(): Unit {
    val h = h()
    val c = true
    if (c) { borrow val i = h.it(); borrow val n = i.nm(); println(n) }
}
fun t13(): Unit {
    val h = h()
    if (h.xs.size > 0) { println("c") }
    borrow val i = h.it()
    println(i.name)
    println(if (i.k > 2) "a" else "b")
}
fun t14(): Unit {
    val h = h()
    borrow val i = h.it()
    println("${i.k + 1}")
}
fun t15(): Unit {
    val m = mapOf("a" to I("m", 4))
    if (m.size > 0) { borrow val j = m; borrow val k = j; borrow val i = k.requireValue("a"); println(i.name) }
}
fun t16(): Unit {
    val h = h()
    if (h.xs.size > 0) { borrow val j = h.m; borrow val i = j.requireValue("a"); println(i.name) }
}
fun t17(): Unit {
    val m = mapOf("a" to I("m", 4))
    for (q in 0..<3) { if (q == 1) continue; borrow val j = m; borrow val i = j.requireValue("a"); println(i.name); if (i.k == 4) break }
    println("${m.size}")
}
fun t18(): Unit {
    val m = mapOf("a" to "v")
    if (m.size > 0) { borrow val j = m; borrow val i = j.requireValue("a"); println(i) }
}
fun t19(): Unit {
    val m = mapOf("a" to 5)
    if (m.size > 0) { borrow val j = m; borrow val i = j.requireValue("a"); println("${i}") }
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
    t12()
    t13()
    t14()
    t15()
    t16()
    t17()
    t18()
    t19()
}
"#,
        b"c\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nx\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nm\n~l\n~m\n~x\nl\n~l\n~m\n~x\nm\n~m\nm\n~m\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nc\nx\na\n~l\n~m\n~x\n4\n~l\n~m\n~x\nm\n~m\nm\n~l\n~m\n~x\nm\n1\n~m\nv\n5\n",
    );
    assert_both_native_entries(
        r#"import koven.algorithms.first
class I(val name: String, val k: Int) { deinit() { println("~" + this.name) }
  fun nm(): borrow String from this = this.name }
class H(val item: I, val m: Map<String, I>, val xs: List<I>) { fun it(): borrow I from this = this.item }
fun h(): H = H(I("x", 3), mapOf("a" to I("m", 4)), listOf(I("l", 5)))
fun pick(borrow h: H): borrow I from h = h.item
fun rr(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun t1(): Unit {
    val h = h()
    for (q in 0..<3) { borrow val i = h.it(); if (q == 0) continue; println(i.name); if (i.k == 3) return }
}
fun t2(): Unit {
    var h = h()
    if (h.xs.size > 0) { borrow val i = h.it(); println(i.name) }
    h = H(I("y", 1), mapOf("a" to I("m", 4)), listOf(I("l", 5)))
    borrow val i = h.it()
    println(i.name)
}
fun t3(): Unit {
    val h = h()
    if (h.xs.size > 0) { borrow val i = h.it(); println(i.name) }
    val q = h
    println("e")
}
fun t4(): Unit {
    val h = h()
    val q = if (h.xs.size > 0) { borrow val i = h.it(); i.k } else 0
    println("${q}")
}
fun t5(): Unit {
    val h = h()
    val f = { borrow val i = h.it(); if (i.k > 1) { println(i.name) } else println("n") }
    f()
    f()
}
fun t6(): Unit {
    val h = h()
    while (true) { borrow val i = h.it(); val o = H(I("u", 2), mapOf("a" to I("m", 4)), listOf(I("l", 5))); println(i.name + o.item.name); if (o.item.k > 1) break }
}
fun t7(): Unit {
    val h = h()
    if (h.xs.size > 0) { borrow val i = h.it(); val o = I("o", 1); when (i.k) { 3 -> { println("three"); return }
 else -> println("z") } }
    println("no")
}
fun t8(): Unit {
    val xs = listOf(h(), h())
    for (x in xs) { borrow val i = x.it(); if (i.k == 3) println(i.name) else println("q") }
}
fun t9(): Unit {
    val h = h()
    if (h.xs.size > 0) { borrow val n = h.item.nm(); println(n) }
}
fun t10(): Unit {
    val h = h()
    if (h.xs.size > 0) { borrow val i = h.it(); borrow val n = i.nm(); if (i.k > 0) { println(n) } }
}
fun t11(): Unit {
    val h = h()
    borrow val n = h.item.nm()
    if (h.xs.size > 0) { println(n) }
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
}
"#,
        b"x\n~l\n~m\n~x\nx\n~l\n~m\n~x\ny\n~l\n~m\n~y\nx\ne\n~l\n~m\n~x\n3\n~l\n~m\n~x\nx\nx\n~l\n~m\n~x\nxu\n~l\n~m\n~u\n~l\n~m\n~x\nthree\n~o\n~l\n~m\n~x\nx\nx\n~l\n~m\n~x\n~l\n~m\n~x\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\nx\n~l\n~m\n~x\n",
    );
}

/// 只读捕获另一个闭包：内层闭包仍属原局部，外层析构后归还借用，内层环境恰好析构一次。
#[test]
fn a_closure_borrows_another_closure() {
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun mk(n: Int): () -> Int { val p = P(n); return move { p.n } }
fun ap(f: () -> Int): Int = f() + 100
fun two(): Int = 2
fun r(b: Boolean): Result<Int, String> { val f = mk(3); val g = { f() + 1 }; val x = q(b)?; println("${x}"); if (g() == 4) return Ok(g()); return Ok(0) }
fun q(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun t1(): Unit {
    val k = 2
    val f = { k + 1 }
    val g = { f() + 1 }
    println("${g()}")
}
fun t2(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    println("${g()}")
    println("${f()}")
    println("${g()}")
}
fun t3(): Unit {
    val f = { 1 + 1 }
    val g = { f() + 1 }
    println("${g()}")
}
fun t4(): Unit {
    val f: (Int) -> String = { a -> "s${a}" }
    val g: (Int) -> String = { a -> f(a) + "!" }
    println(g(4))
}
fun t5(): Unit {
    val p = P(5)
    val f = { p.n }
    val g = { f() + p.n }
    println("${g()}")
    println("${p.n}")
}
fun t6(): Unit {
    val k = 2
    val f = { k + 1 }
    val g = { f() + 1 }
    val h = { g() + f() }
    println("${h()}")
}
fun t7(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    val h = { g() + f() }
    println("${h()}")
}
fun t8(): Unit {
    val f = mk(3)
    println("${ap({ f() + 1 })}")
    println("${f()}")
}
fun t9(): Unit {
    val f = mk(3)
    if (f() > 2) { val g = { f() + 1 }; println("${g()}") }
    println("e")
}
fun t10(): Unit {
    val f = mk(3)
    for (i in 0..<3) { val g = { f() + i }; if (i == 1) continue; println("${g()}") }
}
fun t11(): Unit {
    val f = mk(3)
    val h = mk(4)
    val g = { f() + h() }
    println("${g()}")
}
fun t12(): Unit {
    val f = mk(3)
    val g = { println("in"); println("${f()}") }
    g()
    g()
}
fun t13(): Unit {
    val f = { P(6) }
    val g = { f().n }
    println("${g()}")
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
    t12()
    t13()
}
"#,
        b"4\n4\n3\n4\nd3\n3\ns4!\n10\n5\nd5\n7\n7\nd3\n104\n3\nd3\n4\ne\nd3\n3\n5\nd3\n7\nd4\nd3\nin\n3\nin\n3\nd3\nd6\n6\n",
    );
    assert_both_native_entries(
        r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun mk(n: Int): () -> Int { val p = P(n); return move { p.n } }
fun ap(f: () -> Int): Int = f() + 100
fun two(): Int = 2
fun r(b: Boolean): Result<Int, String> { val f = mk(3); val g = { f() + 1 }; val x = q(b)?; println("${x}"); if (g() == 4) return Ok(g()); return Ok(0) }
fun q(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
fun t1(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    val f2 = f
    println("${f2()}")
}
fun t2(): Unit {
    val f = ::two
    val g = { f() + 1 }
    println("${g()}")
}
fun t3(): Unit {
    val xs = listOf(1, 2)
    val f = { xs.size }
    val g = { f() + 1 }
    println("${g()}")
}
fun t4(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    println("x")
}
fun t5(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    println("${ap(g)}")
    println("${f()}")
}
fun t6(): Unit {
    println("${r(true) is Ok}")
    println("${r(false) is Ok}")
}
fun t7(): Unit {
    val f = mk(3)
    while (true) { val g = { f() + 1 }; if (g() == 4) { println("b"); break } }
    println("${f()}")
}
fun t8(): Unit {
    val f: () -> Result<Int, String> = { q(false) }
    val g: () -> Result<Int, String> = { val v = f()?; Ok(v + 1) }
    println("${g() is Ok}")
}
fun t9(): Unit {
    val f = mk(3)
    val n = if (f() > 1) { val g = { f() + 1 }; g() } else 0
    println("${n}")
}
fun t10(): Unit {
    val k = 1
    val f: (String) -> Int = { s -> s.length + k }
    val g: (String) -> Int = { s -> f(s) * 2 }
    println("${g("abc")}")
}
fun t11(): Unit {
    val a = mk(1)
    val f = { a() + 1 }
    val g = { f() + a() }
    val h = { g() + f() + a() }
    println("${h()}")
    println("${g()}")
    println("${a()}")
}
fun t12(): Unit {
    val f = mk(3)
    val g = { f() + 1 }
    val g2 = g
    println("${g2()}")
}
fun t13(): Unit {
    val f = mk(3)
    val g = (({ f() + 1 }))
    println("${g()}")
}
fun t14(): Unit {
    val f = mk(3)
    println("${ap(move { f() + 1 })}")
}
fun t15(): Unit {
    val f = mk(3)
    for (i in 0..<2) { println("${ap({ f() + i })}") }
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
    t12()
    t13()
    t14()
    t15()
}
"#,
        b"3\nd3\n3\n3\nx\nd3\n104\n3\nd3\n1\nd3\ntrue\nd3\nfalse\nb\n3\nd3\nfalse\n4\nd3\n8\n6\n3\n1\nd1\n4\nd3\n4\nd3\nd3\n104\n103\n104\nd3\n",
    );
}

/// `mk().s?.clone()` 与把 `mk().s` 传给 `String?` 形参：父对象保留到调用完成。
#[test]
fn a_nullable_field_of_a_temporary_is_cloned_or_lent() {
    assert_both_native_entries(
        r#"class I(val t: String?) { deinit() { println("i") } }
class D(val s: String?, val n: String, val i: I) { deinit() { println("d") } }
fun mk(b: Boolean): D { println("mk"); return D(if (b) "q" else null, "n", I(if (b) "t" else null)) }
fun show(s: String?): Unit { if (s == null) println("none") else println(s) }
fun two(a: String?, b: String?): Unit { show(a); show(b) }
fun ln(s: String?): Int { if (s == null) return 0; return s.length }
fun go(b: Boolean): String? { return mk(b).s?.clone() }
fun one(k: Boolean): Int { two(mk(true).s, if (k) return 7 else "z"); return 8 }
fun own(own s: String?): Unit { show(s) }
fun t1(): Unit {
    val t = mk(true).s?.clone()
    println(t ?: "none")
}
fun t2(): Unit {
    val t = mk(false).s?.clone()
    println(t ?: "none")
}
fun t3(): Unit {
    println(mk(true).s?.clone() ?: "none")
    println(mk(false).s?.clone() ?: "none")
}
fun t4(): Unit {
    val t = mk(true).i.t?.clone()
    println(t ?: "none")
}
fun t5(): Unit {
    val t = (mk(true)).s?.clone()
    println(t ?: "none")
}
fun t6(): Unit {
    show(mk(true).s)
    show(mk(false).s)
}
fun t7(): Unit {
    two(mk(true).s, mk(false).s)
}
fun t8(): Unit {
    println("${ln(mk(true).s)}")
}
fun t9(): Unit {
    show(go(true))
    show(go(false))
}
fun t10(): Unit {
    for (i in 0..<3) { if (i == 1) continue; val t = mk(true).s?.clone(); show(t) }
}
fun t11(): Unit {
    show(mk(true).i.t)
}
fun t12(): Unit {
    show("${one(true)}")
    show("${one(false)}")
}
fun t13(): Unit {
    val f: (Boolean) -> D = { b -> D(if (b) "x" else null, "n", I(null)) }
    show(f(true).s)
    val t = f(true).s?.clone()
    show(t)
}
fun t14(): Unit {
    val h = mk(true)
    show(h.s)
    show(h.i.t)
}
fun t15(): Unit {
    val t = (if (ln("a") > 0) mk(true) else mk(false)).s?.clone()
    show(t)
}
fun t16(): Unit {
    show((mk(true)).s)
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
    t9()
    t10()
    t11()
    t12()
    t13()
    t14()
    t15()
    t16()
}
"#,
        b"mk\nd\ni\nq\nmk\nd\ni\nnone\nmk\nd\ni\nq\nmk\nd\ni\nnone\nmk\nd\ni\nt\nmk\nd\ni\nq\nmk\nq\nd\ni\nmk\nnone\nd\ni\nmk\nmk\nq\nnone\nd\ni\nd\ni\nmk\nd\ni\n1\nmk\nd\ni\nq\nmk\nd\ni\nnone\nmk\nd\ni\nq\nmk\nd\ni\nq\nmk\nt\nd\ni\nmk\nd\ni\n7\nmk\nq\nz\nd\ni\n8\nx\nd\ni\nd\ni\nx\nmk\nq\nt\nd\ni\nmk\nd\ni\nq\nmk\nq\nd\ni\n",
    );
}

/// 载荷全可复制的枚举以 `borrow` 或 `inout` 传入后，`borrow val n = e.n` 就地借用载荷。
#[test]
fn a_copyable_payload_is_borrowed_from_a_lent_enum() {
    assert_both_native_entries(
        r#"enum class E { A(n: Int, c: Char), B, C(d: Double);
  fun me(): Int { if (this is E.A) { return this.n + 1 }; return 0 }
  fun mw(): Int = when (this) { is A -> n
 else -> 9 } }
class K(val e: E) { fun g(): Int { if (this.e is E.A) { return 5 }; return 6 } }
fun s1(e: E): Unit { if (e is E.A) { borrow val n = e.n; borrow val c = e.c; println("${n}${c}") } }
fun s2(e: E): Unit { when (e) { is E.A -> { borrow val n = e.n; println("${n}") }
 is E.C -> { borrow val d = e.d; println("${d}") }
 else -> println("b") } }
fun s3(inout e: E): Unit { if (e is E.A) { borrow val n = e.n; println("${n}") }; e = E.C(1.5); if (e is E.C) { borrow val d = e.d; println("${d}") } }
fun s4(inout e: E): Int { when (e) { is E.A -> { borrow val n = e.n; if (n > 2) return n; println("s") }
 else -> {} }; return -1 }
fun s5(e: E): Unit { if (e !is E.A) return; borrow val n = e.n; for (i in 0..<3) { borrow val m = e.n; if (i == 1) continue; println("${n + m + i}") } }
fun t1(): Unit {
    s1(E.A(3, 'x'))
    s1(E.B)
    val a = E.A(4, 'y')
    s1(a)
    s1(a)
}
fun t2(): Unit {
    s2(E.A(3, 'x'))
    s2(E.B)
    s2(E.C(2.5))
}
fun t3(): Unit {
    var a = E.A(3, 'x')
    s3(&a)
    s2(a)
}
fun t4(): Unit {
    var a: E = E.A(3, 'x')
    s3(&a)
    s2(a)
}
fun t5(): Unit {
    var a: E = E.A(3, 'x')
    println("${s4(&a)}")
    a = E.A(1, 'x')
    println("${s4(&a)}")
}
fun t6(): Unit {
    s5(E.A(3, 'x'))
    s5(E.B)
}
fun t7(): Unit {
    val e: E = E.A(7, 'z')
    val f = { when (e) { is E.A -> { borrow val n = e.n; println("${n}") }
 else -> println("no") } }
    f()
    f()
}
fun t8(): Unit {
    val e: E = E.A(7, 'z')
    borrow val r = e
    if (r is E.A) { borrow val n = r.n; println("${n}") }
}
fun main() {
    t1()
    t2()
    t3()
    t4()
    t5()
    t6()
    t7()
    t8()
}
"#,
        b"3x\n4y\n4y\n3\nb\n2.5\n3\n1.5\n1.5\n3\n1.5\n1.5\n3\ns\n-1\n6\n8\n7\n7\n7\n",
    );
}

/// 前端按规则拒绝的写法不变；没有唯一布局的闭包仍在编译期拒绝。
#[test]
fn adjacent_forms_stay_rejected() {
    use super::element_place_internal_errors::{assert_check_rejects, run_single_and_project};
    for (body, code, message) in [
        (
            "val g = mutableListOf(mutableListOf(1), mutableListOf(2))\n for (x in g[1]) { g[1].add(x) }",
            "L0135",
            "conflicts with an active loan",
        ),
        (
            "val g = listOf(mutableListOf(1))\n g[0].add(3)",
            "L0134",
            "",
        ),
        (
            "val f = mk(P(3))\n val g = { f() + 1 }\n val h = f\n println(\"${g()}\")",
            "L0135",
            "move conflicts with an active loan",
        ),
    ] {
        assert_check_rejects(&format!("{P}fun main() {{ {body} }}\n"), code, message);
    }
    let outputs = run_single_and_project(
        "run",
        &format!(
            "{P}fun main() {{ var f = mk(P(3))\n val g = {{ f() + 1 }}\n println(\"${{g()}}\") }}\n"
        ),
    );
    // 构建失败时单文件入口以 2 退出，项目入口以 1 退出。
    for (output, code) in outputs.iter().zip([2, 1]) {
        assert_eq!(output.status.code(), Some(code));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("UnsupportedNode"), "{stderr}");
    }
}
