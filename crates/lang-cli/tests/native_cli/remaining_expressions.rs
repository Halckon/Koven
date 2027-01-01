//! SPEC-1571：遍历元素的容器字段、`withValue` 接函数形参、`inout` 可空值、可空 `when` 候选、枚举成员与 `own`
//! 接收者的捕获，以及把容器元素交给 `inout` 形参。每例都跑单文件与项目两个入口。
use super::*;

fn both(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_both_native_entries(source, expected.as_bytes());
    }
}

/// 遍历元素的容器字段时写兄弟元素：局部、字段、`inout`、`this` 与 `Map` 字段，含提前返回。
#[test]
fn a_container_field_of_an_element_is_iterated() {
    both(&[
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
fun main() { val ps = mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3)))
 for (x in ps[0].xs) { ps[1].n += x }
 println("${ps[1].n}") }
"#,
            "13\n",
        ),
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
class K(val ps: MutableList<P>)
fun main() { val k = K(mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3))))
 for (x in k.ps[0].xs) { k.ps[1].n += x }
 println("${k.ps[1].n}") }
"#,
            "13\n",
        ),
        (
            r#"class P(var n: Int, val m: MutableMap<String, Int>)
fun main() { val ps = mutableListOf(P(1, mutableMapOf("a" to 1)), P(10, mutableMapOf("b" to 2)))
 for ((k, v) in ps[0].m) { ps[1].n += v; println("${k}") }
 println("${ps[1].n}") }
"#,
            "a\n11\n",
        ),
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
fun f(inout ps: MutableList<P>, i: Int): Unit { for (x in ps[0].xs) { ps[1].n += x; if (x == i) { return } } }
fun main() { var ps = mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3)))
 f(&ps, 1); println("${ps[1].n}"); f(&ps, 5); println("${ps[1].n}") }
"#,
            "11\n14\n",
        ),
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
class K(var ps: MutableList<P>, var t: Int) {
 inout fun f(): Unit { for (x in ps[0].xs) { ps[1].n += x; t += 1 } }
 fun g(): Unit { for (x in this.ps[0].xs) { println("${x + ps[1].n}") } } }
fun main() { var k = K(mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3))), 0)
 k.f(); k.g(); println("${k.t}") }
"#,
            "14\n15\n2\n",
        ),
    ]);
}

/// `Map.withValue` 直接接函数形参：借用值、泛型、嵌套 lambda 与改写外部变量的回调，键只求值一次。
#[test]
fn with_value_calls_a_function_parameter() {
    both(&[
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun go(m: Map<String, P>, f: (borrow P) -> Unit): Boolean = m.withValue("a", f)
fun main() { val m = mutableMapOf("a" to P(1)); println("${m.size}"); go2(m, { p -> println("${p.n}") }) }
fun go2(borrow m: MutableMap<String, P>, f: (borrow P) -> Unit): Unit { println("${m.withValue("a", f)}"); println("${m.withValue("b", f)}") }
"#,
            "1\n1\ntrue\nfalse\nd1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun k(i: Int): String { println("k${i}"); return if (i == 0) { "a" } else { "z" } }
fun go(m: Map<String, P>, i: Int, f: (borrow P) -> Unit): Boolean { val g = { m.withValue(k(i), f) }; println("${g()}"); return m.withValue(k(i), f) }
fun ap(f: () -> Unit): Unit { f() }
fun two(m: Map<String, P>, f: (borrow P) -> Unit): Unit { ap({ ap({ println("${m.withValue("a", f)}") }) }) }
fun <V> gen(m: Map<String, V>, f: (borrow V) -> Unit): Int { var c = 0; for (i in 0..<3) { if (m.withValue("a", f)) { c += 1 } }; return c }
fun main() { val m = mapOf("a" to P(1)); var t = 0
 println("${go(m, 0, { p -> println("v${p.n}") })}"); println("${go(m, 1, { p -> println("v${p.n}") })}")
 two(m, { p -> println("w${p.n}") }); println("${gen(m, { p -> t += p.n })} ${t}"); println("${gen(mapOf("a" to 4), { p -> t += p })} ${t}")
 val h: (borrow P) -> Unit = { p -> println("h${p.n}") }; two(m, h) }
"#,
            "k0\nv1\ntrue\nk0\nv1\ntrue\nk1\nfalse\nk1\nfalse\nw1\ntrue\n3 3\n3 15\nh1\ntrue\nd1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun ap(f: () -> Unit): Unit { f() }
fun <V> gen(m: Map<String, V>, f: (borrow V) -> Unit): Int { var c = 0; for (i in 0..<3) { if (m.withValue("a", f)) { c += 1 } }; return c }
fun main() { val m = mapOf("a" to P(1)); var t = 0; println("${gen(m, { p -> t += p.n })} ${t}"); println("${gen(mapOf("a" to 4), { p -> t += p })} ${t}") }
"#,
            "3 3\n3 15\nd1\n",
        ),
    ]);
}

/// `inout` 的可空标量作 Elvis 左侧：每次读取当前值，只在为空时求右侧。
#[test]
fn an_inout_nullable_is_read_by_elvis() {
    both(&[
        (
            r#"fun f(inout o: Int?): Int = o ?: 7
fun main() { var a: Int? = null; println("${f(&a)}"); a = 3; println("${f(&a)}") }
"#,
            "7\n3\n",
        ),
        (
            r#"enum class Co { R, G }
value class V(val a: Int)
fun f(inout o: Int?): Int { val a = o ?: 7; o = a + 1; return (o ?: 0) + (o ?: 1) * 2 }
fun g(inout o: Int?): Int { val a = o ?: return 0; o = null; return a + (o ?: 100) }
fun h(inout o: Double?, inout b: Boolean?): String = "${o ?: 1.5} ${b ?: true} ${if (b ?: false) { 1 } else { 2 }}"
fun i(inout o: Co?): Int = when (o ?: Co.G) { Co.R -> 1; Co.G -> 2 }
fun j(inout o: V?): Int { val z = o ?: V(4); return z.a }
fun side(n: Int): Int { println("s${n}"); return n }
fun k(inout o: Int?): Int = o ?: side(5)
fun l(inout o: Int?, inout p: Int?): Int = o ?: p ?: -3
fun m(inout o: Int?): Int { var t = 0; for (i in 0..<3) { t += o ?: break; o = if (i == 0) { 9 } else { null } }; return t }
fun n(inout o: Int?): Int { val z = { o ?: 6 }; return z() }
fun q(inout o: Int?): Int = f(&o) + (o ?: 0)
fun main() { var a: Int? = null; println("${f(&a)} ${a ?: -9}"); println("${g(&a)} ${a ?: -9}"); println("${g(&a)}")
 var d: Double? = null; var b: Boolean? = false; println(h(&d, &b)); d = 2.5; b = null; println(h(&d, &b))
 var c: Co? = null; println("${i(&c)}"); c = Co.R; println("${i(&c)}"); var v: V? = null; println("${j(&v)}"); v = V(8); println("${j(&v)}")
 println("${k(&a)}"); a = 2; println("${k(&a)}"); var e: Int? = null; println("${l(&e, &a)}"); a = null; println("${l(&e, &a)}"); a = 1; println("${m(&a)}"); println("${n(&a)}"); println("${q(&a)}") }
"#,
            "24 8\n108 -9\n0\n1.5 false 2\n2.5 true 2\n2\n1\n4\n8\ns5\n5\n2\n2\n-3\n10\n6\n32\n",
        ),
    ]);
}

/// `when` 的可空候选与 `inout` 的 `String?` 主体；候选里的临时父对象在比较完成时析构。
#[test]
fn string_when_accepts_nullable_sides() {
    both(&[
        (
            r#"class L(val opt: String?)
fun f(s: String, l: L): Int = when (s) { l.opt -> 1; else -> 2 }
fun main() { println("${f("a", L("a"))}"); println("${f("a", L(null))}"); println("${f("b", L("a"))}") }
"#,
            "1\n2\n2\n",
        ),
        (
            r#"fun len(s: String): Int = if (s == "abc") { 3 } else { 9 }
fun show(s: String): Unit { println("<${s}>") }
fun f(inout s: String?, l: List<String?>): Int = when (s) { null -> 0; "a" -> 1; in l -> 7; else -> len(s) }
fun f2(inout s: String?, l: List<String?>): Unit { when (s) { null -> { s = "u" }; "a" -> { s = null }; in l -> { s = "y" }; else -> { show(s); s = "abc" } } }
fun g(inout s: String?, l: List<String?>): Int = when (s) { in l -> 7; null -> { s = "q"; 0 }; "a", "b" -> 1; else -> 2 }
fun h(inout s: String?, o: String?): Int { var n = 0; while (n < 5) { when (s) { null, "a" -> { s = "zz" }; o -> { s = null; n += 10; continue }; else -> { show(s); s = "a"; break } }; n += 1 }; return n }
fun main() { val l = listOf<String?>("x"); var a: String? = null; println("${f(&a, l)}"); a = "x"; println("${f(&a, l)}${g(&a, l)}"); a = "k"; f2(&a, l); println("${f(&a, l)}${f(&a, l)}"); a = null; println("${g(&a, l)}${g(&a, l)}"); println("${h(&a, "zz")}${h(&a, "u")}"); println("${h(&a, "zz")}${h(&a, "u")}"); if (a == "a") { println("ok") } }
"#,
            "0\n77\n<k>\n33\n02\n<q>\n<zz>\n01\n<zz>\n111\nok\n",
        ),
        (
            r#"fun len(s: String): Int = if (s == "abc") { 3 } else { 9 }
fun f(inout s: String?, l: Map<String, Int>): Int = when (s) { null -> 0; "a" -> 1; else -> len(s) }
fun k(inout s: String, m: Map<String, Int>): Int = when (s) { in m -> 7; else -> 2 }
class D(val t: String?) { deinit() { println("D") } }
fun mk(own s: String?): D { println("mk"); return D(s) }
fun opt(s: String?): String? { println("opt"); return if (s == null) { null } else { "${s}!" } }
fun n(s: String, d: D): Int = when (s) { mk("q").t -> 1; opt("q") -> 2; d.t, opt(null) -> 3; "z" -> 4; else -> 5 }
fun n2(own s: String, own o: String?): Int { val r = when (s) { o -> 1; else -> 2 }; println("r"); return r }
fun n3(xs: List<String?>, s: String): Int { for (x in xs) { when (s) { x -> { return 1 }; else -> {} } }; return 0 }
fun main() { var x = "a"; println("${k(&x, mapOf("a" to 1))}"); var y: String? = "abc"; println("${f(&y, mapOf("a" to 1))}")
 val d = D("dd"); println("${n("q", d)}"); println("${n("q!", d)}"); println("${n("dd", d)}"); println("${n("z", d)}"); println("${n("zz", D(null))}")
 println("${n2("a", "a")}${n2("a", null)}"); println("${n3(listOf<String?>(null, "b"), "b")}${n3(listOf<String?>(null, "b"), "c")}") }
"#,
            "7\n3\nmk\nD\n1\nmk\nD\nopt\n2\nmk\nD\nopt\n3\nmk\nD\nopt\nopt\n4\nmk\nD\nopt\nopt\nD\n5\nr\nr\n12\n10\nD\n",
        ),
    ]);
}

/// 枚举成员的 lambda 省略 `this` 读取载荷，接收者为借用、`inout` 与 `own`。
#[test]
fn enum_members_capture_the_narrowed_payload() {
    both(&[
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: I), B;
 fun g(): Int { if (this is E.A) { val f = { this.item.n }; return f() }; return 0 }
 fun h(): Int { if (this is E.A) { return item.n }; return 0 } }
fun main() { println("${E.A(I(4)).h()}");println("${E.A(I(4)).g()}"); println("${E.B.g()}") }
"#,
            "d4\n4\nd4\n4\n0\n",
        ),
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
fun ap(f: () -> Int): Int = f() + f()
enum class E { A(item: I, k: Int), B(s: String), C;
 fun g(): Int = when (this) { is E.A -> ap({ item.n + k }); is E.B -> { val f = { if (s == "x") { 1 } else { 2 } }; f() }; is E.C -> 0 }
 fun h(): Int { if (this !is E.A) { return -1 }; val f = { val g = { item.n * 2 }; g() + k }; return ap(f) }
 fun st(): String { if (this is E.B) { val f = { "${s}!" }; return f() }; return "-" } }
enum class T<X> { Some(v: X), No; fun g(x: X): Int { if (this is T.Some) { val f = { v }; val y = f(); return 1 }; return 0 } }
fun main() { val a = E.A(I(4), 3); println("${a.g()} ${a.h()} ${a.st()}"); val b = E.B("x"); println("${b.g()} ${b.h()} ${b.st()}"); val c = E.A(I(9), 0); println("${c.g()}") }
"#,
            "14 22 -\n1 -1 x!\n18\nd9\nd4\n",
        ),
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: I), B(s: String, k: Int), C;
 inout fun m(): Int { if (this is E.A) { return item.n }; if (this is E.B) { println(s); return this.k }; return 0 }
 inout fun w(): Int = when (this) { is E.A -> item.n; is E.B -> { val f = { s == "q" }; if (f()) { k } else { 0 } }; is E.C -> 3 }
 inout fun z(): Int { if (this is E.A && item.n > 2) { return m() + 1 }; return w() } }
fun main() { var a = E.A(I(4)); println("${a.m()} ${a.w()} ${a.z()}"); var b = E.B("q", 6); println("${b.m()} ${b.w()} ${b.z()}"); var c = E.C; println("${c.m()}${c.w()}${c.z()}") }
"#,
            "4 4 5\nq\n6 6 6\n033\nd4\n",
        ),
        (
            r#"fun show(s: String): Unit { println(s) }
enum class E { A(n: Int), B(s: String, k: Int);
 fun m(): Unit { if (this is E.B) { val f = { show(s) }; f() } } }
fun main() { var b = E.B("q", 6); b.m() }
"#,
            "q\n",
        ),
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: I), B;
 own fun m(): Int { if (this is E.A) { val f = { item.n }; return f() }; return 0 } 
 inout fun k(): Int { if (this is E.A) { val f = { item.n }; return f() }; return 0 } }
fun main() { var a = E.A(I(4)); println("${a.k()}"); println("${a.m()}") }
"#,
            "4\nd4\n4\n",
        ),
    ]);
}

/// `own` 接收者先于它的析构归还闭包借用：声明逆序、循环内返回与 `?` 提前退出。
#[test]
fn an_owned_receiver_is_captured_by_shared_borrow() {
    both(&[
        (
            r#"class I(val n: Int, val s: String) {
 own fun g(): Int { val f = { this.n + 1 }; return f() }
 own fun h(): String { val f = { "${s}${n}" }; val r = f(); println("x"); return r } }
fun main() { println("${I(4, "a").g()}"); println(I(4, "b").h()) }
"#,
            "5\nx\nb4\n",
        ),
        (
            r#"class R(val n: Int) { deinit() { println("r${n}") } }
class I(val n: Int, val r: R) { deinit() { println("d${n}") }
 own fun g(): Int { val a = R(8); val f = { a.n + r.n }; val b = R(9); println("m"); return f() }
 own fun h(): Int { val f = { val g = { n + this.r.n }; g() }; for (i in 0..<3) { val q = R(20 + i); if (i == 1) { return f() } }; return 0 }
 own fun e(own x: Result<Int, String>): Result<Int, String> { val f = { n }; val v = x?; return Ok(f() + v) }
 own fun t(): Unit { ap({ println("ap${n}") }) } }
fun ap(f: () -> Unit): Unit { f(); f() }
fun main() { println("${I(1, R(2)).g()}"); println("${I(3, R(4)).h()}"); when (I(5, R(6)).e(Ok(2))) { is Ok -> println("ok"); is Err -> println("err") }; when (I(5, R(6)).e(Err("k"))) { is Ok -> println("ok"); is Err -> println("err") }; val z = I(7, R(8)); z.t(); println("end") }
"#,
            "m\nr9\nr8\nd1\nr2\n10\nr20\nr21\nd3\nr4\n7\nd5\nr6\nok\nd5\nr6\nerr\nap7\nap7\nd7\nr8\nend\n",
        ),
    ]);
}

/// `&xs[i]` 交给 `inout` 形参：下标按实参次序求值一次，其余实参就绪后才独占元素。
#[test]
fn a_container_element_is_lent_to_an_inout_parameter() {
    both(&[
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val g = mutableListOf(r(1), r(2)); two(&g[0], &g[1]); println("${g[0].n} ${g[1].n}") }
"#,
            "3 0\ndr0\ndr3\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val g = mutableListOf(r(1), r(2)); mix(&g[0], g[1]); println("${g[0].n} ${g[1].n}") }
"#,
            "3 2\ndr2\ndr3\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); println("${rb(&a.g[idx(1)], idx(2))}"); println("${a.g[1].n}") }
"#,
            "i1\ni2\ndr4\n8\n8\ndr3\ndnew8\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun f(own q: Result<Int, String>): Result<Int, String> { val a = k(); b(&a.g[1], q?); println("s"); return Ok(a.g[1].n) }
fun main() { when (f(Ok(4))) { is Ok -> println("ok"); is Err -> println("err") }; when (f(Err("k"))) { is Ok -> println("ok"); is Err -> println("err") } }
"#,
            "s\ndr3\ndr6\ndr1\nok\ndr3\ndr2\ndr1\nerr\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun f(own q: Result<Int, String>): Result<Int, String> { val a = k(); b(&a.g[q?], 1); println("s"); return Ok(a.g[1].n) }
fun main() { when (f(Ok(1))) { is Ok -> println("ok"); is Err -> println("err") }; when (f(Err("k"))) { is Ok -> println("ok"); is Err -> println("err") } }
"#,
            "s\ndr3\ndr3\ndr1\nok\ndr3\ndr2\ndr1\nerr\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { b(&g[1], 3); println("${g[1].n}") } }
"#,
            "5\ndr5\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun ap(f: (inout R, Int) -> Unit): Unit { val a = k(); f(&a.g[1], 3); println("${a.g[1].n}") }
fun main() { ap(::b) }
"#,
            "5\ndr3\ndr5\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun f(inout g: MutableList<R>): Unit { mix(&g[1], g[0]); for (x in g[0].xs) { mix(&g[1], g[0]); b(&g[1], x) } }
fun main() { var g = mutableListOf(r(1), r(2)); f(&g); println("${g[1].n}") }
"#,
            "8\ndr8\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { for (i in 0..<3) { b(&g[1], i) }; println("${g[1].n}") } }
"#,
            "5\ndr5\ndr1\n",
        ),
    ]);
}

/// 遍历一个元素时把另一个常量下标元素交给 `inout` 形参。
#[test]
fn sibling_elements_are_lent_while_one_is_iterated() {
    both(&[
        (
            r#"class K(val g: MutableList<MutableList<Int>>)
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun main() { val k = K(mutableListOf(mutableListOf(1, 2), mutableListOf(3)))
 for (x in k.g[0]) { push(&k.g[1], x) }
 println("${k.g[1].size}") }
"#,
            "3\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); for (x in a.g[0].xs) { b(&a.g[1], x); a.m += 1 }; println("${a.g[1].n} ${a.m}") }
"#,
            "5 9\ndr3\ndr5\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun f(inout a: K): Unit { for (x in a.g[0].xs) { b(&a.g[1], x + a.m) } }
fun main() { var a = k(); f(&a); println("${a.g[1].n}") }
"#,
            "19\ndr3\ndr19\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
class T(val g: MutableList<R>) { inout fun f(): Unit { for (x in g[0].xs) { b(&g[1], x) }; for (x in this.g[0].xs) { b(&this.g[1], x) } }
 fun q(): Int = g[1].n }
fun main() { var t = T(mutableListOf(r(1), r(2))); t.f(); println("${t.q()}") }
"#,
            "8\ndr8\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); for (x in a.g[0].xs) { println("${rb(&a.g[1], x)}") }; println("${a.g[1].n}") }
"#,
            "dr3\n6\ndnew8\n16\n16\ndr3\ndnew16\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); for (x in a.g[0].xs) { for (y in a.h[0]) { b(&a.g[1], x); push(&a.h[1], y) } }; println("${a.g[1].n} ${a.h[1].size}") }
"#,
            "8 5\ndr3\ndr8\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val o = O(k(), 1); for (x in o.k.g[0].xs) { b(&o.k.g[1], x + o.c); o.c += 1 }; println("${o.k.g[1].n}") }
"#,
            "8\ndr3\ndr8\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); for (x in a.g[0].xs) { if (rb(&a.g[1], x) > 3) { continue }; println("c") } }
"#,
            "dr3\ndnew8\ndr3\ndnew16\ndr1\n",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun f(): Int { val a = k(); for (x in a.g[0].xs) { b(&a.g[1], x); if (x == 1) { return a.g[1].n } }; return 0 }
fun main() { println("${f()}") }
"#,
            "dr3\ndr3\ndr1\n3\n",
        ),
    ]);
}

/// 会重叠的借用、未证明的 case 与 move 捕获接收者仍被拒绝；尚不支持的遍历来源给出普通诊断。
#[test]
fn conflicting_forms_stay_rejected() {
    use super::element_place_internal_errors::assert_check_rejects;
    for (source, code, message) in [
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
fun main() { val ps = mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3)))
 for (x in ps[0].xs) { ps[0].n += x }
 println("${ps[0].n}") }
"#,
            "L0135",
            "conflict",
        ),
        (
            r#"class P(var n: Int, val xs: MutableList<Int>)
fun main() { var ps = mutableListOf(P(1, mutableListOf(1, 2)), P(10, mutableListOf(3))); val i = 1
 for (x in ps[0].xs) { ps[i].n += x } }
"#,
            "L0135",
            "conflict",
        ),
        (
            r#"class P(var n: Int, val xs: MutableList<MutableList<Int>>)
fun main() { val ps = mutableListOf(P(1, mutableListOf(mutableListOf(1, 2))), P(10, mutableListOf(mutableListOf(3))))
 for (x in ps[0].xs[0]) { ps[0].n += x }
 println("${ps[1].n}") }
"#,
            "L0135",
            "conflict",
        ),
        (
            r#"class Q(val ys: List<Int>)
class P(var n: Int, val q: Q, val qs: List<Q>)
fun mk(): MutableList<P> = mutableListOf(P(1, Q(listOf(1, 2)), listOf(Q(listOf(5)))), P(10, Q(listOf(1, 2)), listOf(Q(listOf(6)))))
fun main() { for (x in mk()[0].q.ys) { println("${x}") } }
"#,
            "L0164",
            "iterating a container",
        ),
        (
            r#"class K(val g: MutableList<MutableList<Int>>)
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun main() { val k = K(mutableListOf(mutableListOf(1, 2), mutableListOf(3)))
 for (x in k.g[0]) { push(&k.g[0], x) }
 println("${k.g[1].size}") }
"#,
            "L0135",
            "conflicts with an active loan",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val g = mutableListOf(r(1), r(2)); two(&g[0], &g[0]) }
"#,
            "L0135",
            "conflicts with an active loan",
        ),
        (
            r#"class R(val xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(inout r: R): Unit { r.n += this.n } }
class K(val g: MutableList<R>, var m: Int, val h: MutableList<MutableList<Int>>, val inner: MutableList<Int>)
class O(val k: K, var c: Int)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, mutableListOf(mutableListOf(1, 2), mutableListOf(3)), mutableListOf(5, 6))
fun b(inout r: R, x: Int): Unit { r.n += x }
fun rb(inout r: R, x: Int): Int { r.n += x; r = R(mutableListOf(9), r.n * 2, "new"); return r.n }
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun num(inout a: Int, x: Int): Unit { a += x }
fun push(inout l: MutableList<Int>, x: Int): Unit { l.add(x) }
fun idx(i: Int): Int { println("i${i}"); return i }
fun nope(q: Int?): Int? { val v = q ?: return null; return v }
fun main() { val a = k(); var i = 1; for (x in a.g[0].xs) { b(&a.g[i], x) } }
"#,
            "L0135",
            "conflicts with an active loan",
        ),
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: I), B;
 fun g(): Int { val f = { item.n }; if (this is E.A) { return f() }; return 0 } }
fun main() { println("${E.A(I(4)).g()}") }
"#,
            "L0113",
            "not uniquely available",
        ),
        (
            r#"class I(val n: Int) { deinit() { println("d${n}") } }
fun ap(f: move () -> Int): Int = f()
enum class E { A(item: I), B;
 fun g(): Int { if (this is E.A) { val z = move { item.n }; return ap(z) }; return 0 } }
fun main() { println("${E.A(I(4)).g()}") }
"#,
            "L0138",
            "cannot capture this",
        ),
    ] {
        assert_check_rejects(source, code, message);
    }
}

/// 规范允许但仍不生成的写法继续以 `UnsupportedNode` 失败，不产生可执行文件。
#[test]
fn unsupported_neighbours_fail_without_output() {
    use super::element_place_internal_errors::run_single_and_project;
    for source in [
        // `own` 函数形参属 ADR-0034 §4 的后续决定。
        r#"fun ap(own f: move () -> Int): Int = f()
fun main() { val k = 4; println("${ap(move { k + 1 })}") }
"#,
    ] {
        for (output, code) in run_single_and_project("run", source).iter().zip([2, 1]) {
            assert_eq!(output.status.code(), Some(code), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("UnsupportedNode"), "{stderr}\n{source}");
        }
    }
}

/// 无捕获 `own f: move () -> Int` 在线性表达式（插值、二元运算、表达式体、调用实参、赋值与 `return`）中可端到端运行。
#[test]
fn thin_owned_linear_call_nesting_runs_end_to_end() {
    both(&[
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun main(): Unit {
    println("${apply(move { 42 })}")
}
"#,
            "42\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun main(): Unit {
    val x = 1 + apply(move { 41 })
    println("${x}")
}
"#,
            "42\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun wrapExpr(): Int = 10 + apply(move { 32 })
fun main(): Unit {
    println("${wrapExpr()}")
}
"#,
            "42\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun dbl(x: Int): Int = x * 2
fun main(): Unit {
    println("${dbl(apply(move { 21 }))}")
}
"#,
            "42\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun wrapReturn(): Int {
    return apply(move { 99 })
}
fun main(): Unit {
    println("${wrapReturn()}")
}
"#,
            "99\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun main(): Unit {
    var y = 0
    y = apply(move { 77 })
    println("${y}")
}
"#,
            "77\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun dbl(x: Int): Int = x * 2
fun wrapExpr(): Int = 10 + apply(move { 32 })
fun wrapReturn(): Int {
    return apply(move { 99 })
}
fun main(): Unit {
    println("${apply(move { 42 })}")
    val x = 1 + apply(move { 41 })
    println("${x}")
    println("${wrapExpr()}")
    println("${dbl(apply(move { 21 }))}")
    println("${wrapReturn()}")
}
"#,
            "42\n42\n42\n42\n99\n",
        ),
        (
            r#"fun apply(own f: move () -> Int): Int = f()
fun main(): Unit {
    if (apply(move { 5 }) > 3) {
        println("yes")
    }
    if (apply(move { 42 }) == 42 && true) {
        println("ok")
    }
    val r = when (apply(move { 2 })) {
        1 -> "one"
        2 -> "two"
        else -> "other"
    }
    println(r)
}
"#,
            "yes\nok\ntwo\n",
        ),
    ]);
}

/// `withValue` loans an inout Map read-only until the synchronous callback returns.
#[test]
fn with_value_reborrows_inout_map_for_a_scoped_callback() {
    both(&[
        (
            r#"fun visit(inout m: MutableMap<String, String>): Boolean {
    return m.withValue("a", { value -> println(value) })
}
fun main(): Unit {
    var m = mutableMapOf("a" to "old")
    println("${visit(&m)}")
    m.put("a", "next")
    println("${visit(&m)}")
}
"#,
            "old\ntrue\nnext\ntrue\n",
        ),
        (
            r#"value class Entry(val label: String) {
    fun emit(row: String): Unit { println(this.label); println(row) }
}
fun visit(inout sinks: MutableMap<String, Entry>, key: String, row: String): Boolean {
    return sinks.withValue(key, { value -> value.emit(row) })
}
fun main(): Unit {
    var sinks = mutableMapOf("a" to Entry("old"))
    println("${visit(&sinks, "a", "first")}")
    println("${visit(&sinks, "missing", "silent")}")
    println("${visit(&sinks, "a", "second")}")
    sinks.put("b", Entry("after"))
    println("${visit(&sinks, "b", "third")}")
}
"#,
            "old\nfirst\ntrue\nfalse\nold\nsecond\ntrue\nafter\nthird\ntrue\n",
        ),
    ]);
}

/// MBC01: named inout Map's entry Shared member call completes before Result propagation.
#[test]
fn map_require_value_member_receiver_finishes_before_result_propagation() {
    assert_both_native_entries(
        include_str!("../fixtures/mbc01-direct.ko.in"),
        b"old\nfirst\nok\nfresh\nsecond\nok\nold\nthird\nfailed\nafter\nfourth\nok\n",
    );
}
