//! SPEC-1569：相邻缺口——遍历中写兄弟元素、元素内的 Map、嵌套闭包与 `inout` 捕获、`when` 的字段与 `inout`
//! 候选、临时字段的可空借出，以及函数结果中移交的回退值。每例都跑单文件与项目两个入口。
use super::*;

fn both(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_both_native_entries(source, expected.as_bytes());
    }
}

/// 遍历字段内一个元素时写另一个常量下标元素：直接写、整体替换、`this`、`inout`、两层字段与提前退出。
#[test]
fn sibling_elements_are_written_while_one_is_iterated() {
    both(&[
        (
            r#"class P(var n: Int) { deinit() { println("d${n}") } }
class K(val n: Int, val g: MutableList<MutableList<P>>, val a: MutableList<Int>) { deinit() { println("K") } }
fun mk(): K = K(5, mutableListOf(mutableListOf(P(1), P(2)), mutableListOf(P(3)), mutableListOf(P(4))), mutableListOf(0))
fun main() { var k = mk(); for (p in k.g[0]) { k.g[1].add(P(p.n + 10)); println("${k.g[1].size} ${k.n} ${k.a.size} ${k.g.size}"); println("${k.g[1][0].n}") ; k.g[1][0] = P(9); k.g[1][0].n = 7 }; println("e") }
"#,
            "2 5 1 3\n3\nd3\n3 5 1 3\n7\nd7\ne\nK\nd4\nd12\nd11\nd7\nd2\nd1\n",
        ),
        (
            r#"class P(var n: Int) { deinit() { println("d${n}") } }
class K(val n: Int, val g: MutableList<MutableList<P>>, val a: MutableList<Int>) { deinit() { println("K") } }
fun mk(): K = K(5, mutableListOf(mutableListOf(P(1), P(2)), mutableListOf(P(3)), mutableListOf(P(4))), mutableListOf(0))
fun f(b: Int): Int { val k = mk(); for (p in k.g[0]) { val q = P(50 + p.n); if (b == 0) { k.g[1].add(P(8)); return k.g[1].size }; if (b == 1) { k.g[1].clear(); break }; if (b == 2) { k.g[1].add(P(6)); continue }; k.g[2] = mutableListOf(P(p.n + 20)) }; println("e"); return k.g[1].size }
fun main() { println("${f(0)}"); println("${f(1)}"); println("${f(2)}"); println("${f(3)}") }
"#,
            "d51\nK\nd4\nd8\nd3\nd2\nd1\n2\nd3\nd51\ne\nK\nd4\nd2\nd1\n0\nd51\nd52\ne\nK\nd4\nd6\nd6\nd3\nd2\nd1\n3\nd4\nd51\nd21\nd52\ne\nK\nd22\nd3\nd2\nd1\n1\n",
        ),
        (
            r#"fun r(b: Boolean): Result<Int, String> = if (b) Ok(1) else Err("no")
class P(val n: Int) { deinit() { println("d${n}") } }
class K(val g: MutableList<MutableList<P>>)
fun f(b: Boolean): Result<Int, String> { val k = K(mutableListOf(mutableListOf(P(1)), mutableListOf(P(2)))); for (p in k.g[0]) { k.g[1].add(P(r(b)? + 10)) }; return Ok(k.g[1].size) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun main() { for (i in 0..<2) { println(s(f(i > 0))) } }
"#,
            "d2\nd1\nno\nd11\nd2\nd1\nok2\n",
        ),
        (
            r#"fun go(inout g: MutableList<MutableList<Int>>): Unit { for (x in g[0]) { g[1] = mutableListOf(x, 9); g[2].add(x); println("${g[1][0]} ${g[2].size}") } }
fun main(): Unit { var g = mutableListOf(mutableListOf(1), mutableListOf(2), mutableListOf(2)); go(&g); println("${g[1].size}") }
"#,
            "1 2\n2\n",
        ),
        (
            r#"class K(val g: MutableList<MutableMap<String, Int>>) { deinit() { println("K") } }
fun main() { val k = K(mutableListOf(mutableMapOf("a" to 1, "c" to 3), mutableMapOf("b" to 2))); for ((a, v) in k.g[0]) { k.g[1].put(a.clone(), v); k.g[1]["z"] = v; if (v > 2) break }; println("${k.g[1].size}") }
"#,
            "4\nK\n",
        ),
        (
            r#"class S(val v: String) { deinit() { println("~" + v) } }
class K(val g: MutableList<MutableList<Int>>, var s: S, var t: String, var n: Int) { inout fun go(): Unit { for (x in g[0]) { s = S("a${x}"); g[1].add(x); this.t = t + "b"; n = n + g[1].size; n *= 2; println(t + s.v + "${n}") } } }
fun go(inout k: K): Unit { for (x in k.g[0]) { k.s = S("c${x}"); k.g[1].add(x); k.t = k.t + "d"; k.n = k.n + k.g[1].size; k.n -= 1; println(k.t + k.s.v + "${k.n}") } }
fun main() { var k = K(mutableListOf(mutableListOf(1, 2), mutableListOf(3)), S("b"), "t", 0); k.go(); go(&k) }
"#,
            "~b\ntba14\n~a1\ntbba214\n~a2\ntbbdc117\n~c1\ntbbddc221\n~c2\n",
        ),
        (
            r#"class K(val g: MutableList<MutableList<Int>>, val n: Int)
class R(val k: K, val m: Int, var c: Int)
fun main() { val r = R(K(mutableListOf(mutableListOf(1,2), mutableListOf(3)), 1), 4, 0); for (x in r.k.g[0]) { r.k.g[1].add(x + r.m); r.c += 1 }; println("${r.k.g[1].size} ${r.k.g[1][2]} ${r.c}") }
"#,
            "3 6 2\n",
        ),
        (
            r#"class S(val v: String) { deinit() { println("~" + v) } }
class K(val g: MutableList<Int>, var s: S, var n: Int, var t: String) { deinit() { println("K") }; inout fun go(): Unit { for (x in g) { s = S("n${x}"); n += x; t = "t${n}"; println("${n}" + t + s.v) } } }
fun go(inout k: K): Unit { for (x in k.g) { k.s = S("m${x}"); k.n += x; k.t = "q" ; println("${k.n}" + k.t + k.s.v) } }
fun main() { var k = K(mutableListOf(1,3), S("0"), 0, ""); k.go(); go(&k) }
"#,
            "~0\n1t1n1\n~n1\n4t4n3\n~n3\n5qm1\n~m1\n8qm3\nK\n~m3\n",
        ),
    ]);
}

/// 读取元素内的 Map：下标与键只求值一次，`?` 提前退出时已取得的值照常析构。
#[test]
fn a_map_inside_an_element_is_read() {
    both(&[
        (
            r#"class P(val n: Int, val s: String) { deinit() { println("d${n}") } }
fun ix(n: Int): Int { println("i${n}"); return n }
fun k(s: String): String { println("k" + s); return s.clone() }
fun main() { val ms = listOf(mapOf("a" to P(1, "x")), mapOf("b" to P(2, "y"))); println("${ms[ix(1)].requireValue(k("b")).n} ${ms[ix(0)].requireValue("a").s}"); println("${ms[0].requireValue("a").n + ms[1].requireValue("b").n}"); println("e") }
"#,
            "i1\nkb\ni0\n2 x\n3\ne\nd2\nd1\n",
        ),
        (
            r#"fun r(b: Boolean): Result<Int, String> = if (b) Ok(0) else Err("no")
fun rs(b: Boolean): Result<String, String> = if (b) Ok("a") else Err("nk")
class P(val n: Int) { deinit() { println("d${n}") } }
fun f(i: Int): Result<Int, String> { val ms = listOf(mapOf("a" to P(1))); val q = P(9); println("${ms[r(i > 0)?].requireValue(rs(i > 1)?).n}"); return Ok(i) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun main() { for (i in 0..<3) { println(s(f(i))) } }
"#,
            "d9\nd1\nno\nd9\nd1\nnk\n1\nd9\nd1\nok2\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
class H(val ms: List<Map<String, P>>, val gs: List<List<Map<Int, Int>>>) { deinit() { println("H") }; fun go(i: Int): Unit { println("${ms[i].requireValue("a").n} ${this.gs[0][i].requireValue(3)}") } }
fun main() { val h = H(listOf(mapOf("a" to P(1))), listOf(listOf(mapOf(3 to 4)))); println("${h.ms[0].requireValue("a").n}"); println("${h.gs[0][0].requireValue(3)}"); h.go(0); println("${h.ms[0].size} ${h.ms[0].contains("a")}"); if (h.ms[0].withValue("a", { v -> println("${v.n}") })) println("yes") }
"#,
            "1\n4\n1 4\n1 true\n1\nyes\nH\nd1\n",
        ),
        (
            r#"fun g(inout ms: MutableList<MutableMap<String, Int>>): Int { println("${ms[0].requireValue("a")}"); ms[0]["a"] = 5; println("${ms[0].requireValue("a")}"); return ms[0].get("a") ?: 0 }
fun main() { var ms = mutableListOf(mutableMapOf("a" to 1)); println("${g(&ms)}"); for (m in ms) { println("${m.requireValue("a")}") } }
"#,
            "1\n5\n5\n5\n",
        ),
        (
            r#"fun r(b: Boolean): Result<Int, String> = if (b) Ok(0) else Err("no")
class H(val m: Map<String, Int>) { deinit() { println("H") } }
fun f(i: Int): Result<Int, String> { val hs = listOf(H(mapOf("a" to 1))); hs[r(i > 0)?].m.withValue("a", { v -> println("${v}") }); return Ok(i) }
fun g(i: Int): Result<Int, String> { val hs = listOf(mapOf("a" to 1)); hs[r(i > 0)?].withValue("a", { v -> println("${v}") }); return Ok(i) }
fun s(x: Result<Int, String>): String = when (x) { is Ok -> "ok${x.success}"; is Err -> x.error.clone() }
fun main() { println(s(f(0))); println(s(f(1))); println(s(g(0))); println(s(g(1))) }
"#,
            "H\nno\n1\nH\nok1\nno\n1\nok1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
class H(val ms: MutableList<MutableMap<String, P>>) { deinit() { println("H") }; inout fun go(i: Int): Unit { println("${ms[i].requireValue("a").n}"); ms[i].put("b", P(5)); ms[i].withValue("b", { v -> println("${v.n}") }) } }
fun main() { var h = H(mutableListOf(mutableMapOf("a" to P(1)))); h.go(0); println("${h.ms[0].requireValue("b").n}"); for (m in h.ms) { println("${m.requireValue("a").n}") }; println("e") }
"#,
            "1\n5\n5\n1\ne\nH\nd5\nd1\n",
        ),
        (
            r#"class C(val xs: List<String>, var n: Int) { inout fun go(i: Int): Unit { println(xs[i] + "!"); if (xs[i] == "a") n += 1; println("${n}" + xs[i]) } }
fun main() { var c = C(listOf("a"), 0); c.go(0) }
"#,
            "a!\n1a\n",
        ),
    ]);
}

/// 闭包内再形成闭包，并只读捕获外层已捕获的函数值或把它作实参。
#[test]
fn nested_closures_capture_function_values() {
    both(&[
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val p = P(1); val g = { val h = { p.n + 1 }; h() }; println("${g()}") }
"#,
            "2\nd1\n",
        ),
        (
            r#"fun main() { val n = 2; val f = { n }; val g = { val h = { f() + 1 }; h() + f() }; println("${g()}") }
"#,
            "5\n",
        ),
        (
            r#"fun ap(f: () -> Int): Int = f()
fun main() { val n = 2; val f = { n }; val g = { ap(f) + 1 }; println("${g()}") }
"#,
            "3\n",
        ),
        (
            r#"fun ap(f: () -> Int): Int = f()
fun main() { val n = 2; println("${ap({ val h = { n + 1 }; h() })}") }
"#,
            "3\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val p = P(1); val g = move { val h = { p.n + 1 }; h() }; println("${g()}"); println("e") }
"#,
            "2\ne\nd1\n",
        ),
        (
            r#"fun main() { val f = { 1 }; val g = move { val h = { f() + 1 }; h() }; println("${g()}") }
"#,
            "2\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val g = { val p = P(3); val h = move { p.n + 1 }; h() }; println("${g()}") }
"#,
            "d3\n4\n",
        ),
        (
            r#"fun g(f: () -> Int): Int { val h = { val i = { f() + 1 }; i() }; return h() }
fun main() { println("${g({ 1 })}") }
"#,
            "2\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val p = P(3); val f = { p.n }; val g = { val h = { val i = { f() + p.n }; i() + f() }; h() }; println("${g()}"); println("${p.n}") }
"#,
            "9\n3\nd3\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun g(n: Int): Result<Int, String> = if (n > 1) Err("big") else Ok(n)
fun run(n: Int): Result<Int, String> { val p = P(n); val f = { p.n }; val k = { val h = { f() + p.n }; h() }; val v = g(k())?; println("v${v}"); return Ok(k()) }
fun main() { println((run(0) is Ok).toString()); println((run(1) is Ok).toString()) }
"#,
            "v0\nd0\ntrue\nd1\nfalse\n",
        ),
        (
            r#"fun <T> ap(x: T, f: (T) -> Int): Int = f(x)
fun main() { val k = "abc"; val f: (String) -> Int = { x -> x.length + k.length }; val g = { ap("zz", f) + ap("q", { y -> f(y) + 100 }) }; println("${g()}") }
"#,
            "109\n",
        ),
        (
            r#"fun <T> ap(x: T, f: (T) -> Int): Int { val g = { val h = { f(x) + 1 }; h() }; return g() }
fun main() { println("${ap("abc", { s -> s.length })}${ap(4, { s -> s * 2 })}") }
"#,
            "49\n",
        ),
        (
            r#"fun mk(n: Int): move () -> Int { val f = move { n + 1 }; val g = move { val h = { val i = { f() + n }; i() }; h() }; return g }
fun main() { val m = mk(4); println("${m()}${m()}") }
"#,
            "99\n",
        ),
        (
            r#"fun ap(f: () -> Int): Int = f()
fun main() { val f = { 1 }; val g = { val f2 = { f() + 1 }; val r = ap(f2) + ap(f); r }; val h = { ap(g) + ap(f) }; println("${ap(h)}") }
"#,
            "4\n",
        ),
        (
            r#"fun ap(f: () -> Int): Int = f()
fun main() { for (i in 0..<3) { val g = { val h = { i * 2 }; if (i == 1) 100 else h() }; println("${ap(g)}") } }
"#,
            "0\n100\n4\n",
        ),
    ]);
}

/// 从未调用的闭包照样拥有环境，环境与体内资源各析构一次。
#[test]
fn uncalled_closures_release_what_they_own() {
    both(&[
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val p = P(1); val q = P(2); val f = move { p.n + q.n }; println("e") }
"#,
            "e\nd2\nd1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val p = P(1); val f = { p.n }; println("e") }
"#,
            "e\nd1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { if (1 > 0) { val p = P(1); val f = move { p.n }; println("e") }; println("z") }
"#,
            "e\nd1\nz\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { for (i in 0..<2) { val p = P(i); val f = move { p.n }; if (i == 0) continue; println("e${i}") }; println("z") }
"#,
            "d0\ne1\nd1\nz\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun main() { val f: (Int) -> Int = { x -> val p = P(x); val h = move { p.n + x }; h() }; println("z"); println("${f(4)}") }
"#,
            "z\nd4\n8\n",
        ),
    ]);
}

/// 闭包只读捕获 `inout` 形参：闭包结束后可再写入，已判型的枚举可读载荷。
#[test]
fn an_inout_parameter_is_captured_by_shared_borrow() {
    both(&[
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: P), B }
fun go(inout e: E): Unit { if (e is E.A) { val f = { e.item.n }; println("${f()}") } }
fun main() { var e = E.A(P(1)); go(&e); println("end") }
"#,
            "1\nend\nd1\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: P), B }
fun go(inout e: E): Unit { if (e is E.A) { val f = { e.item.n + 1 }; println("${f()}"); e = E.B } }
fun main() { var e = E.A(P(1)); go(&e); println("end") }
"#,
            "2\nd1\nend\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
enum class E { A(item: P), B }
fun ap(f: () -> Int): Int = f()
fun go(inout e: E): Int { if (e is E.A) { return ap({ e.item.n }) }; return 0 }
fun main() { var e = E.A(P(1)); println("${go(&e)}"); println("end") }
"#,
            "1\nend\nd1\n",
        ),
        (
            r#"fun go(inout e: String): Int { val f = { e.length }; val r = f(); e = "zz"; return r }
fun main() { var e = "abc"; println("${go(&e)}"); println(e) }
"#,
            "3\nzz\n",
        ),
        (
            r#"class P(var n: Int)
fun ap(f: () -> Int): Int = f()
fun go(inout e: P): Int { val r = ap({ e.n }); e.n = 9; return r }
fun main() { var e = P(1); println("${go(&e)}"); println("${e.n}") }
"#,
            "1\n9\n",
        ),
        (
            r#"enum class E { A(n: P), B }
class P(val n: Int) { deinit() { println("d${n}") } }
fun go(inout e: E): Int { if (e is E.A) { val g = { val h = { e.n.n + 1 }; h() + e.n.n }; val r = g(); e = E.B; return r }; return 0 }
fun main() { var e = E.A(P(4)); println("${go(&e)}"); println("${go(&e)}") }
"#,
            "d4\n9\n0\n",
        ),
        (
            r#"class C(var n: Int) { inout fun go(): Int { val f = { this.n + 1 }; val r = f(); n = 9; return r } }
fun main() { var c = C(1); println("${c.go()} ${c.n}") }
"#,
            "2 9\n",
        ),
        (
            r#"class C(var n: Int, var xs: MutableList<Int>) { inout fun go(): Int { val f = { val g = { n + this.xs[0] }; g() }; val r = f() + n; xs.add(1); n = 9; return r + ap2({ xs.size }) } }
fun ap2(f: () -> Int): Int = f()
fun main() { var c = C(1, mutableListOf(5)); println("${c.go()} ${c.n}") }
"#,
            "9 9\n",
        ),
        (
            r#"class P(var n: Int, val s: String) { deinit() { println("d${n}") } }
fun show(p: P): Unit { println("${p.n}" + p.s) }
fun go(inout p: P): Int { val f = { p.n + p.s.length }; show(p); println(p.s); val m = p.n; p.n.toString(); val r = f() + m; p.n = 7; p = P(8, "z"); return r }
fun main() { var p = P(1, "ab"); println("${go(&p)}"); println("${p.n}") }
"#,
            "1ab\nab\nd7\n4\n8\nd8\n",
        ),
        (
            r#"class Q(val n: Int, val s: String)
class P(var n: Int, val xs: MutableList<Int>, val q: Q, val m: Map<String, Int>)
fun len(s: String): Int = s.length
fun two(a: Int, b: Int): Int = a * 10 + b
fun go(inout p: P): Int { val f = { p.n + p.xs.size }; println("${p.xs.size} ${p.xs[0]} ${p.q.n}" + p.q.s); println("${len(p.q.s)} ${p.m.requireValue("a")} ${p.m.get("a") ?: 0}"); for (x in p.xs) { println("${x + p.n}") }; val z = two(p.n, p.q.n); return f() + z }
fun main() { var p = P(1, mutableListOf(3, 4), Q(2, "qq"), mapOf("a" to 6)); println("${go(&p)}") }
"#,
            "2 3 2qq\n2 6 6\n4\n5\n15\n",
        ),
        (
            r#"enum class E { A(n: Int, s: String), B }
fun go(inout e: E): Int { val f = { if (e is E.A) { e.n } else { 0 } }; if (e is E.A) println(e.s); val r = f(); e = E.B; return r + f2(e) }
fun f2(e: E): Int = when (e) { is E.A -> 1; else -> 2 }
fun main() { var e = E.A(2, "ab"); println("${go(&e)}") }
"#,
            "ab\n4\n",
        ),
        (
            r#"class C(var n: Int, var xs: MutableList<Int>) { inout fun go(): Int { val f = { xs.size + n }; val a = n + xs.size + xs[0]; for (x in xs) { println("${x}") }; val r = f() + a; n = 3; xs.add(1); return r } }
fun main() { var c = C(1, mutableListOf(5)); println("${c.go()} ${c.n} ${c.xs.size}") }
"#,
            "5\n9 3 2\n",
        ),
    ]);
}

/// `when` 的字段候选与 `inout` 候选只在比较期间借用；临时父对象在比较完成时析构。
#[test]
fn string_when_candidates_borrow_fields_and_inout_parameters() {
    both(&[
        (
            r#"fun go(inout s: String, t: String): Unit { println(when (t) { s, "q" -> "y"; else -> "n" }) }
fun main() { var s = "a"; go(&s, "a"); go(&s, "q"); go(&s, "z") }
"#,
            "y\ny\nn\n",
        ),
        (
            r#"class P(val text: String)
fun go(l: P, s: String): Int = when (s) { l.text -> 1; "b" -> 2; else -> 3 }
fun main() { val l = P("a"); println("${go(l, "a")}${go(l, "b")}${go(l, "c")}") }
"#,
            "123\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
fun main() { val p = P("a"); val l = P("b"); val m = P("a"); println(when (p.text) { l.text -> "L"; "z", m.text -> "M"; else -> "E" }); println("end") }
"#,
            "M\nend\nd a\nd b\nd a\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
fun go(own p: P, own l: P, own m: P): Int { when (p.text) { l.text -> { println("L"); return 1 }; m.text -> { println("M ${l.text}"); return 2 }; else -> println("E") }; println("tail"); return 3 }
fun main() { println("${go(P("a"), P("a"), P("c"))}"); println("${go(P("a"), P("b"), P("a"))}"); println("${go(P("a"), P("b"), P("c"))}") }
"#,
            "L\nd c\nd a\nd a\n1\nM b\nd a\nd b\nd a\n2\nE\ntail\nd c\nd b\nd a\n3\n",
        ),
        (
            r#"class P(val text: String)
class Q(val p: P)
fun go(q: Q, s: String?): Int = when (s) { null -> 0; q.p.text -> 1; else -> 3 }
fun main() { val l = Q(P("a")); println("${go(l, "a")}${go(l, null)}${go(l, "c")}") }
"#,
            "103\n",
        ),
        (
            r#"class P(val text: String, val alt: String) { fun k(s: String): Int = when (s) { text -> 1; this.alt -> 2; else -> 3 } }
fun main() { val l = P("a", "b"); println("${l.k("a")}${l.k("b")}${l.k("c")}") }
"#,
            "123\n",
        ),
        (
            r#"fun go(inout s: String, inout t: String): Int = when (s) { t -> 1; "x" -> 2; else -> 3 }
fun main() { var s = "a"; var t = "a"; println("${go(&s, &t)}"); t = "x"; println("${go(&t, &s)}") }
"#,
            "1\n2\n",
        ),
        (
            r#"class P(var text: String)
fun go(inout l: P, s: String): Int = when (s) { l.text -> { l.text = "z"; 1 }; "b" -> 2; else -> 3 }
fun main() { var l = P("a"); println("${go(&l, "a")}${go(&l, "a")}${go(&l, "z")}"); println(l.text) }
"#,
            "131\nz\n",
        ),
        (
            r#"fun go(inout s: String): Unit { when (s) { "a" -> { s = "b" }; s -> { println("same"); s = "q" }; else -> println("no") } }
fun main() { var s = "a"; go(&s); println(s); go(&s); println(s) }
"#,
            "b\nsame\nq\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
fun go(): String? { val l = P("a"); val x = P("x"); for (i in 0..<3) { val m = P("m${i}"); when ("m1") { l.text -> println("no"); m.text -> { println("hit"); return x.text.clone() }; else -> continue } }; return null }
fun main() { println(go() ?: "none") }
"#,
            "d m0\nhit\nd m1\nd x\nd a\nx\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
fun mk(s: String): P { println("mk"); return P(s.clone()) }
fun main() { val s = "b"; println("${when (s) { "a" -> 1; mk("c").text -> 2; mk("b").text -> 3; mk("z").text -> 7; else -> 4 }}"); println("end") }
"#,
            "mk\nd c\nmk\nd b\n3\nend\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
fun mk(s: String): P { println("mk"); return P(s.clone()) }
fun go(n: Int): Int { for (i in 0..<3) { when ("m${i}") { mk("m1").text, "m2" -> { return i + n }; else -> continue } }; return 9 }
fun main() { println("${go(1)}") }
"#,
            "mk\nd m1\nmk\nd m1\n2\n",
        ),
        (
            r#"class P(val text: String) { deinit() { println("d ${text}") } }
class Q(val p: P) { deinit() { println("dq") } }
fun mk(s: String): Q { println("mk"); return Q(P(s.clone())) }
fun main() { val s = "b"; println("${when (s) { mk("b").p.text -> 3; else -> 4 }}"); println("end") }
"#,
            "mk\ndq\nd b\n3\nend\n",
        ),
    ]);
}

/// 临时对象的字段以可空视图借出，父对象保留到调用返回或提前退出。
#[test]
fn a_temporary_field_lends_a_nullable_view() {
    both(&[
        (
            r#"class P(val n: String) { deinit() { println("d") } }
fun mk(): P = P("a")
fun show(s: String?): Unit { if (s != null) println(s) else println("null") }
fun main() { show(mk().n) }
"#,
            "a\nd\n",
        ),
        (
            r#"fun show(s: String?, t: String?): Unit { if (s != null && t != null) println("${s}${t}") else println("nn") }
class P(val n: String, val q: List<Int>) { deinit() { println("d ${n}") } }
class W(val p: P)
fun mk(s: String): P { println("mk"); return P(s.clone(), listOf(1)) }
fun sz(x: List<Int>?): Int { if (x != null) return x.size; return -1 }
fun fst(s: String?, d: Int): Int { return d }
fun go(i: Int): Int? { show(W(mk("w")).p.n, mk("z").n); println("${sz(mk("q").q)}"); val k = fst(mk("r").n, if (i > 0) i else { return null }); return k }
fun main() { println("${go(1) ?: -9}"); println("${go(0) ?: -9}") }
"#,
            "mk\nmk\nwz\nd z\nd w\nmk\nd q\n1\nmk\nd r\n1\nmk\nmk\nwz\nd z\nd w\nmk\nd q\n1\nmk\nd r\n-9\n",
        ),
    ]);
}

/// 函数结果 `a ?: b` 移交 `T`：未选中的回退值在出口析构一次。
#[test]
fn a_returned_fallback_moves_a_generic_owner() {
    both(&[
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun <T> keep(own a: T?): T? = a
fun <T> pick(own a: T?, own b: T): T = keep(a) ?: b
fun main() { println("${pick<Int>(null, 2)}${pick<Int>(1, 2)}"); println(pick<String>(null, "x") + pick<String>("y", "z")); println("${pick<List<Int>>(null, listOf(1,2)).size}"); println("end") }
"#,
            "21\nxy\n2\nend\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun pick(own a: P?, own b: P, c: Boolean): P { if (c) { return a ?: (b) }; println("no"); return b }
fun main() { println("${pick(P(1), P(2), true).n}"); println("${pick(null, P(4), true).n}"); println("${pick(P(5), P(6), false).n}") }
"#,
            "d2\nd1\n1\nd4\n4\nno\nd5\nd6\n6\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
class Q { fun go(own a: P?, own b: P): P = a ?: b }
fun main() { val q = Q(); println("${q.go(P(1), P(2)).n}"); println("${q.go(null, P(4)).n}") }
"#,
            "d2\nd1\n1\nd4\n4\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun use(p: P): Int = p.n
fun go(own a: P?, own b: P): P { println("${use(b)}"); val s = "str"; return a ?: b }
fun main() { println("${go(P(1), P(2)).n}"); println("${go(null, P(4)).n}") }
"#,
            "2\nd2\nd1\n1\n4\nd4\n4\n",
        ),
        (
            r#"class P(val n: Int) { deinit() { println("d${n}") } }
fun <T> keep(own a: T?): T? = a
fun <T> pick(own a: T?, own b: T): T { val k = keep(a); return k ?: b }
fun main() { val z: P? = null; val q = pick<P>(z, P(2)); println("${q.n}"); val p = pick<P>(P(1), P(3)); println("${p.n}") }
"#,
            "2\nd3\n1\nd1\nd2\n",
        ),
    ]);
}

/// 前端按规则拒绝的写法不变。
#[test]
fn conflicting_forms_stay_rejected() {
    use super::element_place_internal_errors::assert_check_rejects;
    for (source, code, message) in [
        (
            "class K(val g: MutableList<MutableList<Int>>)\nfun main() { val k = K(mutableListOf(mutableListOf(1), mutableListOf(2)))\n for (x in k.g[0]) { k.g[0].add(x) } }\n",
            "L0135",
            "conflicts with an active",
        ),
        (
            "fun set(inout s: String): String { s = \"z\"\n return \"z\" }\nfun go(inout s: String): Int = when (s) { set(&s) -> 1; else -> 2 }\nfun main() { var s = \"a\"\n println(\"${go(&s)}\") }\n",
            "L0135",
            "conflicts with an active loan",
        ),
        (
            "fun go(inout n: Int): Int { val f = { n + 1 }\n n = 5\n return f() }\nfun main() { var n = 1\n println(\"${go(&n)}\") }\n",
            "L0135",
            "conflicts with an active",
        ),
        (
            "fun main() { var c = 0\n val f = { c += 1 }\n val g = { f() }\n g()\n println(\"${c}\")\n g() }\n",
            "L0135",
            "conflicts with an active exclusive loan",
        ),
        (
            "fun <T> pick(own a: T?, b: T): T = a ?: b\nfun main() { println(\"${pick<Int>(1, 2)}\") }\n",
            "L0133",
            "cannot move a non-Copyable value",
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
        // 可写闭包不能再被另一个闭包捕获（SPEC-1570）。
        "fun main() { var c = 0\n val f = { c += 1 }\n val g = { f() }\n g() }\n",
        // 循环体整体借用容器的所有者时，不能证明与写入的元素不相交。
        "class K(val g: MutableList<MutableList<Int>>, val n: Int)\nfun show(k: K): Unit { println(\"${k.n}\") }\nfun main() { val k = K(mutableListOf(mutableListOf(1), mutableListOf(3)), 1)\n for (x in k.g[0]) { k.g[1].add(x)\n show(k) } }\n",
    ] {
        for (output, code) in run_single_and_project("run", source).iter().zip([2, 1]) {
            assert_eq!(output.status.code(), Some(code), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("UnsupportedNode"), "{stderr}\n{source}");
        }
    }
    // SPEC-1576: 回退值之后声明的资源可通过条件所有权槽安全运行并按逆序析构。
    let elvis_with_trailing_owner = "class P(val n: Int) { deinit() { println(\"d${n}\") } }\nfun pick(own a: P?, own b: P, own c: P): P = a ?: b\nfun main() { println(\"${pick(P(1), P(2), P(3)).n}\") }\n";
    for output in run_single_and_project("run", elvis_with_trailing_owner) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}
