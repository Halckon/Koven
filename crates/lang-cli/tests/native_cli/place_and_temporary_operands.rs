//! 字段、元素与临时对象作操作数，以及循环来源组合的原生缺口（SPEC-1563）。
use super::*;

/// Guide 10：方法内 `borrow val` 可命名 `this` 的字段；`inout` 方法在它存续时仍可写兄弟字段。
#[test]
fn a_borrow_val_names_a_field_of_this() {
    assert_both_native_entries(
        r#"import koven.algorithms.first
class P(val n: Int, val s: String) { deinit() { println("~P") }
    fun view(): borrow String from this = this.s }
value class V(val n: Int, val s: String) { fun f(): Int { borrow val q = this.s
    return q.length + this.n } }
class C(var xs: MutableList<Int>, var ys: MutableList<String>, val m: Map<Int, String>, val p: P, var n: Int) {
    deinit() { println("~C") }
    fun reads(b: Boolean): Int { borrow val q = this.xs
        if (b) { return q[1] }
        borrow val r = q
        borrow val p = this.p
        borrow val n = this.p.n
        for (x in r) { println("${x}") }
        return r.size + p.n + n }
    fun loops(): Unit { for (i in 0..<3) { borrow val q = this.ys
        if (i == 1) { continue }
        println("${i}${q[0]}") } }
    fun views(): Unit { borrow val a = this.ys.first()
        borrow val b = this.m.requireValue(1)
        borrow val c = this.p.view()
        println(a + b + c) }
    inout fun siblings(): Unit { borrow val q = this.xs
        borrow val a = this.p.view()
        this.n = q.size
        this.ys.add("y${q[0]}")
        this.ys[0] = "z"
        println("${this.n}${a}") } }
fun main() { var c = C(mutableListOf(5, 2), mutableListOf("a"), mapOf(1 to "m"), P(7, "p"), 0)
    println("${c.reads(true)}")
    println("${c.reads(false)}")
    c.loops()
    c.views()
    c.siblings()
    println("${c.n}${c.ys[0]}${c.ys[1]}${V(4, "ab").f()}") }
"#,
        b"2\n5\n2\n16\n0a\n2a\namp\n2p\n2zy56\n~C\n~P\n",
    );
}

/// Guide 10：`rc.value.n` 读取共享载荷的标量字段，临时 `Rc` 只求值一次。
#[test]
fn an_rc_value_class_field_is_read_directly() {
    assert_both_native_entries(
        r#"value class V(val n: Int, val b: Boolean)
value class W(val v: V, val c: Char)
class H(val r: Rc<V>)
enum class E { A, B }
value class X(val e: E)
fun mk(): Rc<V> { println("mk"); return Rc(V(6, true)) }
fun p(r: Rc<V>): Int = r.value.n + 1
fun main() { val x = Rc(V(5, true)); println("${x.value.n}${x.value.b}")
 val y = x.share()
 println("${y.value.n + x.value.n}")
 val w = Rc(W(V(8, false), 'c')); println("${w.value.v.n}${w.value.c}")
 println("${p(x)}"); println("${mk().value.n}")
 val h = H(Rc(V(9, false))); println("${h.r.value.n}")
 if (x.value.b) { println("t") }
 val e = Rc(X(E.B)); when (e.value.e) { E.A -> println("A"); E.B -> println("B") }
 val rs = listOf(Rc(V(1, true))); println("${rs[0].value.n}")
 val z: Rc<V>? = Rc(V(2, true)); if (z != null) { println("${z.value.n}") } }
"#,
        b"5true\n10\n8c\n6\nmk\n6\n9\nt\nB\n1\n2\n",
    );
}

/// Guide 12：查询的键、Map、容器与下标都可以是临时对象的字段；父对象求值一次，查询完成后析构一次。
#[test]
fn a_field_of_a_temporary_is_a_query_operand() {
    assert_both_native_entries(
        r#"class D(val n: Int, val s: String) { deinit() { println("~${this.n}") } }
value class K(val a: Int)
class C(val n: Int, val k: K, val s: String, val d: D) { deinit() { println("~C") } }
fun mk(): C { println("mk"); return C(1, K(2), "s", D(3, "t")) }
fun mm(): Map<Int, Int> { println("mm"); return mapOf(1 to 2) }
fun main() { val m = mapOf(1 to 2)
 println("${mk().n in m}")
 println("${m.contains(mk().n)}")
 println("${m[mk().n] ?: 0}")
 println("${mk().n !in mm()}")
 println("${mm().contains(mk().n)}")
 val mv = mapOf(K(2) to 1)
 println("${mk().k in mv}")
 println("${mk().d.n in m}") }
"#,
        b"mk\n~C\n~3\ntrue\nmk\n~C\n~3\ntrue\nmk\n~C\n~3\n2\nmk\nmm\n~C\n~3\nfalse\nmm\nmk\n~C\n~3\ntrue\nmk\n~C\n~3\ntrue\nmk\n~C\n~3\nfalse\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int, val s: String) { deinit() { println("~${this.n}") } }
class C(val s: String) { deinit() { println("~C") } }
fun mk(): C { println("mk"); return C("s") }
fun main() { val m = mapOf("s" to 2)
 println("${mk().s in m}")
 println("${m.contains(mk().s)}")
 println("${m[mk().s] ?: 0}") }
"#,
        b"mk\n~C\ntrue\nmk\n~C\ntrue\nmk\n~C\n2\n",
    );
    assert_both_native_entries(
        r#"class C(val s: String, val n: Int) { deinit() { println("~C") } }
fun mk(): C { println("mk"); return C("s", 1) }
fun main() { var m = mutableMapOf(1 to 2)
 m[mk().n] = 5
 println("${m[1] ?: 0}")
 println("${m.remove(mk().n) ?: 0}")
 println("${C("a", 3).n in m}")
 m.put(mk().n, mk().n)
 println("${m.size}") }
"#,
        b"mk\n~C\n5\nmk\n~C\n5\n~C\nfalse\nmk\n~C\nmk\n~C\n1\n",
    );
}

/// 列表字段的 `in` 走标准库的 `contains`，父对象在比较完成后析构一次。
#[test]
fn membership_in_a_temporary_list_field_drops_the_parent_once() {
    assert_both_native_entries(
        r#"class C(val xs: List<Int>, val ys: MutableList<String>) { deinit() { println("~C") } }
fun mk(): C { println("mk"); return C(listOf(1), mutableListOf("a${1}")) }
fun main() { println("${1 in mk().xs}")
 if (2 !in mk().xs) { println("no") }
 println("${"a1" in mk().ys}") }
"#,
        b"mk\n~C\ntrue\nmk\n~C\nno\nmk\n~C\ntrue\n",
    );
}

/// 查询的另一个操作数提前退出时，已形成的父对象先于外层局部析构。
#[test]
fn leaving_a_query_early_drops_the_temporary_once() {
    assert_both_native_entries(
        r#"class C(val s: String, val n: Int, val xs: List<Int>, val m: Map<Int, Int>) { deinit() { println("~C${this.n}") } }
class L(val s: String) { deinit() { println("~L" + this.s) } }
fun mk(k: Int): C { println("mk${k}"); return C("s${k}", k, listOf(7, 8), mapOf(1 to 5, 2 to 6)) }
fun k(b: Boolean): Int { println("k"); return if (b) 1 else 2 }
fun f(b: Boolean): Int { val l = L("x")
 println("${mk(1).xs[if (b) return 3 else 1]}")
 println("${mk(2).m.size}")
 if (mk(3).m[k(b)] == null) { println("null") } else { println("some") }
 println("${mk(4).m[if (b) 1 else return 5] ?: 0}")
 return 2 }
fun g(b: Boolean): Boolean { val l = L("g")
 return (if (b) return true else 1) in mk(1).m }
fun h(b: Boolean): Boolean { val m = mapOf("s1" to 2)
 return mk(1).s in (if (b) return false else m) }
fun lp(): Unit { val m = mapOf(1 to 7)
 for (i in 0..<3) { if (mk(i).n in m) { continue }
  println("${i}${mk(i + 10).xs[if (i == 2) break else 0]}") } }
fun main() { println("${f(true)}"); println("${f(false)}"); println("${g(true)}${g(false)}"); println("${h(true)}"); println("${h(false)}"); lp() }
"#,
        b"mk1\n~C1\n~Lx\n3\nmk1\n~C1\n8\nmk2\n~C2\n2\nmk3\nk\n~C3\nsome\nmk4\n~C4\n~Lx\n5\n~Lg\nmk1\n~C1\n~Lg\ntruetrue\nmk1\n~C1\nfalse\nmk1\n~C1\ntrue\nmk0\n~C0\nmk10\n~C10\n07\nmk1\n~C1\nmk2\n~C2\nmk12\n~C12\n",
    );
}

/// Guide 11：`mk().s.clone()` 复制后析构父对象。
#[test]
fn a_text_field_of_a_temporary_is_cloned() {
    assert_both_native_entries(
        r#"class I(val t: String) { deinit() { println("~I") } }
class C(val s: String, val i: I) { deinit() { println("~C") }
 fun me(): String = this.s.clone() }
value class V(val s: String, val n: Int)
fun mk(): C { println("mk"); return C("a", I("b")) }
fun mv(): V { println("mv"); return V("v", 1) }
fun find(k: Int): C? = if (k == 0) null else mk()
fun main() { println(mk().s.clone())
 val x = mk().s.clone()
 println(x)
 println(mk().i.t.clone())
 println(mv().s.clone())
 println(find(1)!!.s.clone())
 println(C("q", I("r")).s.clone())
 println((mk()).s.clone())
 println(mk().s.toString())
 println((if (x == "a") mk() else mk()).s.clone())
 println(mk().s.clone() + mk().i.t.clone()) }
"#,
        b"mk\n~C\n~I\na\nmk\n~C\n~I\na\nmk\n~C\n~I\nb\nmv\nv\nmk\n~C\n~I\na\n~C\n~I\nq\nmk\n~C\n~I\na\nmk\n~C\n~I\na\nmk\n~C\n~I\na\nmk\n~C\n~I\nmk\n~C\n~I\nab\n",
    );
}

/// Guide 12：`ms[i].size` 与 `ms[i].contains(k)` 只借用元素，下标求值一次。
#[test]
fn a_map_element_is_queried_in_place() {
    assert_both_native_entries(
        r#"fun mk(): List<Map<Int, Int>> { println("mk"); return listOf(mapOf(1 to 2)) }
class H(val ms: List<Map<Int, String>>)
fun ix(): Int { println("ix"); return 0 }
fun q(ms: List<Map<Int, Int>>): Int = ms[ix()].size
fun q2(inout ms: MutableList<MutableMap<Int, Int>>): Int = ms[0].size
fun main() { val ms = listOf(mapOf(1 to 2), mapOf(3 to 4, 5 to 6))
 println("${ms[1].size}")
 println("${ms[0].contains(1)}${ms[ix()].contains(3)}")
 println("${q(ms)}")
 val h = H(listOf(mapOf(1 to "a")))
 println("${h.ms[0].size}")
 val g = listOf(listOf(mapOf(7 to 7)))
 println("${g[0][0].size}${g[0][0].contains(7)}")
 var mm = mutableListOf(mutableMapOf(1 to 1))
 println("${q2(&mm)}") }
"#,
        b"2\nix\ntruefalse\nix\n1\n1\n1true\n1\n",
    );
    assert_both_native_entries(
        r#"fun f(ms: List<Map<Int, Int>>, b: Boolean): Boolean { val s = "x${1}"
 val r = ms[0].contains(if (b) return false else 1)
 println(s)
 return r }
fun g(ms: List<Map<Int, Int>>, b: Boolean): Int { return ms[if (b) return 9 else 0].size }
fun main() { val ms = listOf(mapOf(1 to 2)); println("${f(ms, true)}${f(ms, false)}"); println("${g(ms, true)}${g(ms, false)}") }
"#,
        b"x1\nfalsetrue\n91\n",
    );
}

/// Guide 12：遍历一个常量下标的元素时，可整体替换另一个常量下标的元素；旧值在新值写入后析构。
#[test]
fn a_sibling_element_is_replaced_while_iterating() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("~${this.n}") } }
fun f(b: Boolean): Int { val g = mutableListOf(mutableListOf(D(1), D(3)), mutableListOf(D(2)), mutableListOf())
 for (x in g[1]) { for (y in g[0]) { g[2] = mutableListOf(D(x.n * 10 + y.n))
   if (b) { return y.n } } }
 g[0] = mutableListOf()
 println("end")
 return g[2].size }
fun h(): Unit { val g = arrayOf(mutableListOf("a"), mutableListOf("b"))
 for (x in g[0]) { g[1] = mutableListOf(x.clone(), "z") }
 println("${g[1].size}") }
fun rp(): Unit { var g = mutableListOf(mutableListOf(1, 2), mutableListOf(2))
 for (x in g[0]) { g[1] = mutableListOf(x, x) }
 g.add(mutableListOf(1)); println("${g.size}${g[1][0]}") }
fun main() { println("${f(true)}"); println("${f(false)}"); h(); rp() }
"#,
        b"~21\n~2\n~3\n~1\n1\n~21\n~3\n~1\nend\n~23\n~2\n1\n2\n32\n",
    );
}

/// 字段、元素、`borrow val` 别名与临时容器可任意嵌套遍历，提前退出时由内到外析构。
#[test]
fn nested_loops_over_places_and_temporaries_return() {
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
class C(val ys: List<T>) { deinit() { println("~C") } }
fun mk(): List<T> { println("mk"); return listOf(T(1), T(2)) }
fun f(c: C, k: Int): Int { val l = T(100)
 for (y in mk()) { for (x in c.ys) { if (x.n == k) { return x.n + y.n } } }
 return 9 }
fun main() { println("${f(C(listOf(T(4), T(5))), 5)}"); println("${f(C(listOf(T(4), T(5))), 6)}") }
"#,
        b"mk\n~2\n~1\n~100\n~C\n~5\n~4\n6\nmk\n~2\n~1\n~100\n~C\n~5\n~4\n9\n",
    );
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
fun mk(): List<T> { println("mk"); return listOf(T(1), T(2)) }
fun f(c: List<T>, k: Int): Int { borrow val a = c
 for (x in a) { for (y in mk()) { if (y.n == k) { return x.n } } }
 return 9 }
fun main() { println("${f(listOf(T(4)), 2)}"); println("${f(listOf(T(4)), 3)}") }
"#,
        b"mk\n~2\n~1\n~4\n4\nmk\n~2\n~1\n~4\n9\n",
    );
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
class C(val ys: List<T>)
fun mk(): List<T> { println("mk"); return listOf(T(1), T(2)) }
fun f(c: C): Int { var t = 0
 for (y in mk()) { for (x in c.ys) { if (x.n == 5) { break } 
   t += x.n } 
   if (t > 4) { break } }
 for (x in c.ys) { for (y in mk()) { if (y.n == 1) { continue } 
   t += y.n } }
 return t }
fun main() { println("${f(C(listOf(T(4), T(5))))}") }
"#,
        b"mk\n~2\n~1\nmk\n~2\n~1\nmk\n~2\n~1\n~5\n~4\n12\n",
    );
}

/// `while` 与 `loop` 内的 `for` 不影响兄弟分支输出插值。
#[test]
fn a_while_body_mixes_for_and_interpolating_branches() {
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
fun mk(k: Int): List<T> { println("mk"); return listOf(T(k), T(k + 1)) }
fun main() { var i = 0
 while (i < 3) { for (x in mk(i * 10)) { println("x${x.n}") }
  if (i == 1) { println("a${i}") } else { println("b") }
  i += 1 }
 while (i < 5) { i += 1
  if (i == 4) { println("c"); continue }
  for (x in listOf(i)) { println("${x}") } } }
"#,
        b"mk\nx0\nx1\n~1\n~0\nb\nmk\nx10\nx11\n~11\n~10\na1\nmk\nx20\nx21\n~21\n~20\nb\nc\n5\n",
    );
}

/// 实参的下标在借出元素之前求值，其中的 `return`、`break`、`continue` 正常退出。
#[test]
fn an_element_index_leaves_the_call_early() {
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
class U(val s: String, val t: T, val n: Int)
class H(val us: List<U>, val names: List<String>) { fun f(b: Boolean): Int { println(this.names[if (b) return 9 else 0])
 return 1 } }
fun f(h: H, b: Boolean): Int { val l = T(1)
 println(h.us[if (b) return 9 else 0].s)
 println("${h.us[if (!b) return 8 else 0].n}")
 return 1 }
fun ix(b: Boolean): Result<Int, String> = if (b) Result.Err("e") else Result.Ok(0)
fun g(h: H, b: Boolean): Result<Int, String> { val l = T(2)
 println(h.names[0])
 return Result.Ok(1) }
fun lp(h: H): Unit { for (i in 0..<3) { println(h.names[if (i == 0) continue else 0])
  println(h.us[if (i == 1) continue else 0].s) } }
fun main() { val h = H(listOf(U("u", T(7), 5)), listOf("n"))
 println("${f(h, true)}${f(h, false)}")
 println("${h.f(true)}${h.f(false)}")
 when (g(h, true)) { is Result.Ok -> println("ok"); is Result.Err -> println("err") }
 when (g(h, false)) { is Result.Ok -> println("ok"); is Result.Err -> println("err") }
 lp(h) }
"#,
        b"~1\nu\n~1\n98\nn\n91\nn\n~2\nok\nn\n~2\nok\nn\nn\nu\n~7\n",
    );
    assert_both_native_entries(
        r#"class T(val n: Int) { deinit() { println("~${this.n}") } }
class H(val names: List<String>)
fun f(xs: List<String>, b: Boolean): Int { val t = T(1)
 println(xs[if (b) return 9 else 0])
 return 1 }
fun g(xs: List<String>, b: Boolean): String = (xs[if (b) return "z" else 0]).clone()
fun h(h: H, b: Boolean): Int { println(h.names[if (b) return 9 else 0])
 return 1 }
fun p(s: String): Unit { println(s) }
fun q(xs: List<String>, b: Boolean): Int { p(xs[if (b) return 9 else 0])
 return 1 }
fun main() { println("${f(listOf("q"), true)}${f(listOf("q"), false)}"); println(g(listOf("w"), true)); println(g(listOf("w"), false))
 println("${h(H(listOf("n")), true)}${h(H(listOf("n")), false)}")
 println("${q(listOf("k"), true)}${q(listOf("k"), false)}") }
"#,
        b"~1\nq\n~1\n91\nz\nw\nn\n91\nk\n91\n",
    );
    assert_both_native_entries(
        r#"fun f(xs: List<String>): Unit { for (i in 0..<3) { println(xs[if (i == 1) continue else i]) }
 var i = 0
 while (true) { println(xs[if (i == 1) break else i])
  i += 1 } }
fun main() { f(listOf("a", "b", "c")) }
"#,
        b"a\nc\na\n",
    );
}
