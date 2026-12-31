//! SPEC-1573：循环内直接传入的可写闭包、可写闭包捕获拥有型变量、判空后的 `inout` 可空主体原地改写、两层以上
//! 字段链接收者同时借用根的另一字段、临时值字段不可赋值，以及 MoveOnly 枚举的整体判等候选。
//! 每例都跑单文件与项目两个入口；期望输出含 `deinit`，因此同时固定析构次序与次数。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

/// 把公共声明与每例的正文拼成一个程序，核对两个入口的输出。
fn both(prelude: &str, cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{prelude}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(prelude: &str, cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{prelude}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

const CLOSURES: &str = r#"class P(var n: Int) { deinit() { println("d${n}") } }
class Q(var n: Int)
enum class E { A(x: Int), B }
enum class M { A(p: P), B }
fun ap(f: () -> Unit): Unit { f(); f() }
fun ap2(a: String, n: Int, f: () -> Unit): Unit { println(a); f(); println("${n}") }
fun hop(f: () -> Unit): Unit { ap(f); f() }
fun apn(n: Int, f: () -> Unit): Unit { for (i in 0..<n) { f() } }
fun mk(n: Int): P { println("m${n}"); return P(n) }
fun w(i: Int): Int { println("w${i}"); return i }
"#;

const RECORDS: &str = r#"class R(var n: Int, val name: String) { deinit() { println("d${n}") }
 inout fun label(s: String): Unit { n += 1; println(s) }
 inout fun hit(): Unit { n += 1 } 
 fun get(): Int { return n } }
class K(val g: MutableList<R>, var name: String, var r: R)
fun r(n: Int): R = R(n, "r")
fun k(): K = K(mutableListOf(r(1), r(2)), "k", r(9))
fun rd(g: MutableList<R>): Int { return g.size }
fun idx(i: Int): Int { println("i${i}"); return i }
"#;

const NESTED: &str = r#"class R(var n: Int, val name: String) { deinit() { println("d${n}") }
 inout fun hit(): Unit { n += 1 }
 fun get(): Int { return n } }
class K(var g: MutableList<R>, var name: String, var r: R)
fun r(n: Int): R = R(n, "r")
fun k(): K = K(mutableListOf(r(1), r(2)), "k", r(9))
fun rd(x: R?): Int { return x?.n ?: 0 }
fun rr(x: R): Int { return x.n }
fun rl(x: MutableList<R>?): Int { return x?.size ?: 0 }
enum class M { A(r: R), B }
value class W(var r: R)
"#;

const CHAINS: &str = r#"class R(var n: Int, val name: String) { deinit() { println("d${n}") }
 inout fun label(s: String): Unit { n += 1; println(s) } }
class K(val g: MutableList<R>, val name: String)
class O(val k: K, val s: String)
class V(var a: Int)
class D(var a: Int) { deinit() { println("D${a}") } }
class P(var n: Int) { deinit() { println("d${n}") } }
enum class M { A(p: P), B }
fun r(n: Int): R = R(n, "r")
"#;

const TEMPORARIES: &str = r#"class V(var a: Int) { inout fun hit(): Unit { a += 1 }; deinit() { println("d${a}") } }
class S(var s: String, val q: Int)
value class P(var x: Int)
class H(var p: P, var v: V)
fun mk(): V = V(1)
fun mh(): H = H(P(1), V(2))
fun inc(inout x: Int): Unit { x += 1 }
"#;

const ENUMS: &str = r#"enum class F { On(text: String), Off, Two(a: Int, b: String) }
fun mk(s: String): F { println("mk${s}"); return F.On(s.clone()) }
"#;

/// 循环内直接传入可写闭包：每次迭代重新借出外层变量，`break`、`continue`、`return` 都在归还之后离开。
#[test]
fn writable_closures_run_inside_loops() {
    both(
        CLOSURES,
        &[
            (
                r#"fun main() { var m = 0; for (i in 0..<3) { ap({ m = m + i }) }; println("${m}") }"#,
                "6\n",
            ),
            (
                r#"fun main() { var m = 0; var i = 0; while (i < 3) { ap({ m = m + i }); i += 1 }; println("${m}") }"#,
                "6\n",
            ),
            (
                r#"fun main() { var m = 0; for (i in 0..<3) { for (j in 0..<2) { ap({ m = m + i * j }) }; ap({ m += 1 }) }; println("${m}") }"#,
                "12\n",
            ),
            (
                r#"fun main() { var m = 0; val xs = listOf(1,2,3); for (x in xs) { ap({ m = m + x }) }; println("${m}") }"#,
                "12\n",
            ),
            (
                r#"fun main() { var m = 0; for (i in 0..<9) { if (i == 1) { continue }; ap({ m = m + i }); if (m > 8) { break } }; println("${m}") }"#,
                "10\n",
            ),
            (
                r#"fun f(): Int { var m = 0; for (i in 0..<9) { ap({ m = m + i }); if (m > 8) { return m }; ap({ m += 1 }) }; return m }
fun main() { println("${f()}") }"#,
                "10\n",
            ),
            (
                r#"fun main() { for (i in 0..<3) { var m = i; ap({ m = m + 1 }); println("${m}") } }"#,
                "2\n3\n4\n",
            ),
            (
                r#"fun main() { var a = 0; var b = 1; for (i in 0..<3) { ap({ a = a + b; b = b + i }) }; println("${a} ${b}") }"#,
                "13 7\n",
            ),
            (
                r#"fun main() { var m = 0; if (true) { while (true) { ap({ m += 1 }); if (m >= 4) { break } } }; println("${m}") }"#,
                "4\n",
            ),
            (
                r#"fun main() { var m = 0; for (i in 0..<3) { when (i) { 0 -> ap({ m += 1 }); 1 -> { ap({ m += 10 }) }; else -> ap({ m += 100 }) } }; println("${m}") }"#,
                "222\n",
            ),
            (
                r#"fun main() { for (i in 0..<2) { var p = P(i); ap({ p = P(p.n + 10) }); println("${p.n}") } }"#,
                "d0\nd10\n20\nd20\nd1\nd11\n21\nd21\n",
            ),
            (
                r#"fun main() { var s = ""; for (x in listOf("a", "b")) { ap({ s = s + x }) }; println(s) }"#,
                "aabb\n",
            ),
            (
                r#"fun main() { var s = "s"; for (i in 0..<2) { ap2("a${i}", w(i), { s = s + "${i}" }) }; println(s) }"#,
                "w0\na0\n0\nw1\na1\n1\ns01\n",
            ),
        ],
    );
}

/// 可写闭包捕获 `String`、带 `deinit` 的对象、容器、枚举及其可空形式；旧值恰好析构一次。
#[test]
fn writable_closures_replace_owned_captures() {
    both(
        CLOSURES,
        &[
            (
                r#"fun main() { var s = "a"; ap({ s = s + "x" }); println(s) }"#,
                "axx\n",
            ),
            (
                r#"fun main() { var p = P(1); ap({ p = P(2) }); println("${p.n}") }"#,
                "d1\nd2\n2\nd2\n",
            ),
            (
                r#"fun main() { var e = E.A(1); ap({ e = E.B }); println(if (e == E.B) "B" else "A") }"#,
                "B\n",
            ),
            (
                r#"fun main() { var e: M = M.A(P(1)); ap({ e = M.A(P(2)) }); println("x") }"#,
                "d1\nd2\nx\nd2\n",
            ),
            (
                r#"fun main() { var p: P? = null; ap({ p = P(2) }); println("${p?.n ?: 0}") }"#,
                "d2\n2\nd2\n",
            ),
            (
                r#"fun main() { var xs = mutableListOf(1); ap({ xs = mutableListOf(2, 3) }); println("${xs.size}") }"#,
                "2\n",
            ),
            (
                r#"fun main() { var s = "a"; for (i in 0..<2) { ap({ s = s + "${i}" }) }; println(s) }"#,
                "a0011\n",
            ),
            (
                r#"fun main() { var p = P(1); for (i in 0..<9) { if (i == 1) { continue }; ap({ p = P(p.n + 1) }); if (p.n > 5) { break }; println("i${i}") }; println("${p.n}") }"#,
                "d1\nd2\ni0\nd3\nd4\ni2\nd5\nd6\n7\nd7\n",
            ),
            (
                r#"fun f(x: Int): Int { var p = P(1); for (i in 0..<9) { ap({ p = P(p.n + 1) }); if (p.n > x) { return p.n } }; return 0 }
fun main() { println("${f(4)}") }"#,
                "d1\nd2\nd3\nd4\nd5\n5\n",
            ),
            (
                r#"fun main() { var p = P(1); for (i in 0..<2) { hop({ p = P(p.n + 1) }) }; println("${p.n}") }"#,
                "d1\nd2\nd3\nd4\nd5\nd6\n7\nd7\n",
            ),
            (
                r#"fun main() { var xs = mutableListOf(P(1)); for (i in 0..<2) { ap({ xs = mutableListOf(P(xs.size + 1), P(i)) }) }; println("${xs.size}") }"#,
                "d1\nd0\nd2\nd0\nd3\nd1\nd3\n2\nd1\nd3\n",
            ),
            (
                r#"fun main() { var a = P(1); var b = P(2); ap({ a = P(b.n + 1); b = P(a.n + 1) }); println("${a.n} ${b.n}") }"#,
                "d1\nd2\nd3\nd4\n5 6\nd6\nd5\n",
            ),
            (
                r#"fun g(i: Int): Result<Int, String> { if (i > 1) { return Err("bad") }; return Ok(i) }
fun f(): Result<Int, String> { var p = P(0); for (i in 0..<4) { val k = g(i)?; ap({ p = P(p.n + k) }) }; return Ok(p.n) }
fun main() { val r = f(); println(if (r is Ok) "ok" else "err") }"#,
                "d0\nd0\nd0\nd1\nd2\nerr\n",
            ),
            (
                r#"fun main() { var m = 0; for (i in 0..<2) { ap({ m += P(i + 1).n; println("m${m}") }) }; println("${m}") }"#,
                "d1\nm1\nd1\nm2\nd2\nm4\nd2\nm6\n6\n",
            ),
            (
                r#"fun main() { var p: P? = null; for (i in 0..<3) { ap({ if (p == null) { p = P(i) } else { p = null } }) }; println("${p?.n ?: 7}") }"#,
                "d0\nd1\nd2\n7\n",
            ),
            (
                r#"fun f(q: Int?): Unit { var m = 0; if (q != null) { ap({ m += q }) }; println("${m}") }
fun main() { f(3); f(null) }"#,
                "6\n0\n",
            ),
            (
                r#"fun main() { var p = P(1); apn(0, { p = P(2) }); println("${p.n}"); apn(3, { p = P(p.n * 2) }); println("${p.n}") }"#,
                "1\nd1\nd2\nd4\n8\nd8\n",
            ),
        ],
    );
}

/// 闭包借用期间不能再访问同一变量，`val` 与对象字段不能由闭包改写。
#[test]
fn writable_closure_conflicts_are_rejected() {
    rejected(
        CLOSURES,
        &[
            (
                r#"fun ap2(n: Int, f: () -> Unit): Unit { f() }
fun main() { var s = 1; ap2(s, { s = 2 }) ; println("${s}") }"#,
                "L0135",
            ),
            (
                r#"fun ap2(n: String, f: () -> Unit): Unit { f() }
fun main() { var s = "a"; ap2(s, { s = "b" }) }"#,
                "L0135",
            ),
            (
                r#"fun main() { var xs = mutableListOf(1); for (x in xs) { ap({ xs = mutableListOf(x) }) } }"#,
                "L0135",
            ),
            (
                r#"fun main() { val s = 1; for (i in 0..<2) { ap({ s = 2 }) } }"#,
                "L0134",
            ),
            (
                r#"fun main() { var p = P(1); ap({ p.n += 1 }); println("${p.n}") }"#,
                "L0135",
            ),
            (
                r#"class Z(var n: Int) { inout fun hit(): Unit { n += 1 } }
fun main() { var z = Z(1); ap({ z.hit() }); println("${z.n}") }"#,
                "L0135",
            ),
        ],
    );
}

/// 被闭包捕获的可空变量不收窄，`== null` 仍只读取空标记。
#[test]
fn captured_nullable_roots_compare_with_null() {
    both(
        CLOSURES,
        &[
            (
                r#"fun main() { var p: P? = P(1); ap({ p = null }); println(if (p == null) "n" else "y") }"#,
                "d1\nn\n",
            ),
            (
                r#"fun main() { var p: P? = P(1); ap({ p = P(2) }); if (p != null) { println("y") }; println("e") }"#,
                "d1\nd2\ny\ne\nd2\n",
            ),
            (
                r#"fun main() { var p: String? = "a"; ap({ p = "b" }); if (p != null) { println("y") }; println("e") }"#,
                "y\ne\n",
            ),
            (
                r#"fun main() { var p: P? = P(1); if (p != null) { ap({ p = null }) }; println("e") }"#,
                "d1\ne\n",
            ),
            (
                r#"fun main() { var p: P? = P(1); ap({ p = null }); while (p == null) { p = P(4) }; println("e") }"#,
                "d1\ne\nd4\n",
            ),
            (
                r#"fun main() { var p: MutableList<Int>? = null; ap({ p = mutableListOf(1) }); println(if (p == null) "n" else "y") }"#,
                "y\n",
            ),
        ],
    );
}

/// 判空后的 `inout` 可空容器与对象原地改写；提前返回时调用方得到完整的值。
#[test]
fn tested_inout_nullables_mutate_in_place() {
    both(
        RECORDS,
        &[
            (
                r#"fun f(inout g: MutableList<R>?, q: Int): Int { if (g == null) { return 0 }; g.add(r(3)); if (q == 1) { return g.size }; g[idx(1)].n += idx(3); g[0] = r(7); println("${rd(g)}"); return g[1].n }
fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); println("${f(&g, 1)}"); println("${f(&g, 2)}"); if (g != null) { println("${g.size}") }; g = null; println("${f(&g, 2)}") }"#,
                "3\ni1\ni3\nd1\n4\n5\n4\nd3\nd3\nd5\nd7\n0\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { val x = g.removeAt(0); println("${x.n}"); g.clear(); g.add(r(5)) } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); f(&g); if (g != null) { println("${g.size}") } }"#,
                "1\nd2\nd1\n1\nd5\n",
            ),
            (
                r#"fun f(inout g: MutableList<Int>?): Unit { if (g != null) { for (i in 0..<3) { if (i == 1) { continue }; g.add(i); if (g.size > 9) { break } }; g[0] += 5; g[1] = 8 } }
fun main() { var g: MutableList<Int>? = mutableListOf(1); f(&g); if (g != null) { println("${g.size} ${g[0]} ${g[1]}") } }"#,
                "3 6 8\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g != null) { g.hit(); g.n += 1; g.label("q"); println("${g.get()}") } }
fun main() { var g: R? = r(1); f(&g); f(&g); println("e") }"#,
                "q\n4\nq\n7\ne\nd7\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g != null) { g.hit(); g = null }; println(if (g == null) "n" else "y"); if (g == null) { g = r(5) } }
fun main() { var g: R? = r(1); f(&g); println("e"); f(&g); println("z") }"#,
                "d2\nn\ne\nd6\nn\nz\nd5\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { for (x in g) { println("${x.n}") }; g.add(r(3)); for (x in g) { println("${x.n}") } } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g); println("e") }"#,
                "1\n1\n3\ne\nd3\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?, q: Boolean): Unit { while (g != null && g.size < 5) { g.add(r(g.size)); if (q) { return } } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g, true); f(&g, false); if (g != null) { println("${g.size}") } }"#,
                "5\nd4\nd3\nd2\nd1\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableMap<Int, Int>?): Unit { if (g != null) { g.put(1, 2); g[3] = 4; println("${g.size}"); g.remove(1) } }
fun main() { var g: MutableMap<Int,Int>? = mutableMapOf(3 to 4); f(&g); if (g != null) { println("${g.size}") } }"#,
                "2\n1\n",
            ),
            (
                r#"fun h(inout g: MutableList<R>?): Unit { if (g != null) { g.add(r(4)) } }
fun f(inout g: MutableList<R>?): Unit { if (g != null) { g.add(r(3)); h(&g) }; if (g != null) { println("${g.size}") } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); f(&g); println("e") }"#,
                "4\ne\nd4\nd3\nd2\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?, q: Int?): Unit { if (g != null) { g.add(r(q ?: return)); println("a") } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g, 2); f(&g, null); if (g != null) { println("${g.size}") } }"#,
                "a\n2\nd2\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { g[idx(0)].hit(); g[1].label("w"); println("${g[0].n} ${g[1].n}") } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); f(&g); println("e") }"#,
                "i0\nw\n2 3\ne\nd3\nd2\n",
            ),
            (
                r#"fun inc(inout x: Int): Unit { x += 1 }
fun f(inout g: R?): Unit { if (g != null) { inc(&g.n); println("${g.n}") } }
fun main() { var g: R? = r(1); f(&g); println("e") }"#,
                "2\ne\nd2\n",
            ),
            (
                r#"fun inc(inout x: R): Unit { x.n += 1 }
fun f(inout g: MutableList<R>?): Unit { if (g != null) { inc(&g[0]); println("${g[0].n}") } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g); println("e") }"#,
                "2\ne\nd2\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?, a: Boolean): Unit { if (g != null) { if (a) { g.add(r(3)) } else { println("${g.size}") }; println("${g.size}"); g[0].n = 4 } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g, true); f(&g, false); println("e") }"#,
                "2\n2\n2\ne\nd3\nd4\n",
            ),
            (
                r#"fun f(inout g: MutableList<String>?): Unit { if (g != null) { val s = g[0].clone(); g[1] = s; g.add("${g[0]}!") ; println(g[2]) } }
fun main() { var g: MutableList<String>? = mutableListOf("a", "b"); f(&g); if (g != null) { println("${g[1]}") } }"#,
                "a!\na\n",
            ),
        ],
    );
    rejected(
        RECORDS,
        &[(
            r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { for (x in g) { g.add(r(1)) } } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g) }"#,
            "L0135",
        )],
    );
}

/// 分支与循环中改写后重新判空；`?.`、`replace` 与多个 `inout` 根互不影响。
#[test]
fn tested_inout_nullables_reprove_across_control_flow() {
    both(
        NESTED,
        &[
            (
                r#"fun f(inout g: R?): Int { val a = g?.n ?: 4; g = r(5); return a + (g?.n ?: 1) }
fun main() { var g: R? = r(1); println("${f(&g)}"); println("e") }"#,
                "d1\n6\ne\nd5\n",
            ),
            (
                r#"fun f(inout g: R?): Int { return rd(g) + (if (g != null) rr(g) else 0) }
fun main() { var g: R? = r(1); println("${f(&g)}"); println("e") }"#,
                "2\ne\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?): Int { val a = rl(g); if (g != null) { g.add(r(3)) }; return a + rl(g) }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); println("${f(&g)}"); println("e") }"#,
                "3\ne\nd3\nd1\n",
            ),
            (
                r#"fun f(inout g: R?, inout h: R?): Unit { if (g != null && h != null && g.n < h.n) { g.n = 10; h.n = 11 } else { println("no") } }
fun main() { var g: R? = r(1); var h: R? = r(2); f(&g, &h); f(&g, &h); f(&h, &g); println("e") }"#,
                "no\ne\nd11\nd10\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g == null || g.n > 5) { g = r(1); return }; g.n += 3; println("${g.n}") }
fun main() { var g: R? = null; f(&g); f(&g); f(&g); f(&g); println("e") }"#,
                "4\n7\nd7\ne\nd1\n",
            ),
            (
                r#"fun f(inout g: K?): Unit { if (g != null) { for (i in 0..<2) { g.g.add(r(i)); if (i == 0) { g.r.n += 1 } }; for (x in g.g) { println("${x.n}") } } }
fun main() { var g: K? = k(); f(&g); println("e") }"#,
                "1\n2\n0\n1\ne\nd10\nd1\nd0\nd2\nd1\n",
            ),
            (
                r#"fun f(inout g: K?, k: Int): Int { while (g != null) { g.r.n += 1; if (g.r.n > k) { return g.r.n }; if (g.r.n == 12) { g = null } }; return 0 }
fun main() { var g: K? = k(); println("${f(&g, 10)}"); println("${f(&g, 20)}"); println("e") }"#,
                "11\nd12\nd2\nd1\n0\ne\n",
            ),
            (
                r#"fun f(inout g: R?, a: Boolean): Unit { if (g != null) { g.n += 1; if (a) { g.n += 1 }; println("${g.n}") } }
fun main() { var g: R? = r(1); f(&g, true); f(&g, false); println("e") }"#,
                "3\n4\ne\nd4\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g != null) { for (i in 0..<2) { println("${g.n}"); if (i == 0) { g.n += 1 } }; println("${g.n}") } }
fun main() { var g: R? = r(1); f(&g); println("e") }"#,
                "1\n2\n2\ne\nd2\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g != null) { g = r(g.n + 1) } }
fun main() { var g: R? = r(1); f(&g); println("e") }"#,
                "d1\ne\nd2\n",
            ),
            (
                r#"fun f(inout g: MutableMap<Int, R>?): Unit { if (g != null) { g.put(1, r(4)); println("${g.size}"); if (g.size > 1) { g.remove(1); return } }; println("end") }
fun main() { var g: MutableMap<Int, R>? = mutableMapOf(2 to r(2)); f(&g); println("e") }"#,
                "2\nd4\ne\nd2\n",
            ),
            (
                r#"fun f(inout g: R?): Unit { if (g != null) { val o = replace(&g, null); println("${o?.n ?: 0}") }; g = r(3) }
fun main() { var g: R? = r(1); f(&g); println("e") }"#,
                "1\nd1\ne\nd3\n",
            ),
            (
                r#"fun h(x: R?): R? { return null }
fun f(inout g: MutableList<R>?, inout o: Int): Unit { if (g == null) { o = 1; return }; if (g.size == 1) { o = 2; g.add(r(2)); return }; o = g.size; g.clear() }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); var o = 0; f(&g, &o); println("${o}"); f(&g, &o); println("${o} ${g?.size ?: 9}"); g = null; f(&g, &o); println("${o}") }"#,
                "2\nd2\nd1\n2 0\n1\n",
            ),
        ],
    );
}

/// 较长字段链的末端作独占接收者或实参时，根的其他字段仍可借用。
#[test]
fn long_field_chains_lend_sibling_fields() {
    both(
        CHAINS,
        &[
            (
                r#"fun main() { val o = O(K(mutableListOf(r(1)), "k"), "s"); o.k.g[0].label(o.s); println("${o.k.g[0].n}") }"#,
                "s\n2\nd2\n",
            ),
            (
                r#"fun f(inout o: O): Unit { o.k.g[0].label(o.s) }
fun main() { var o = O(K(mutableListOf(r(1)), "k"), "s"); f(&o); println("${o.k.g[0].n}") }"#,
                "s\n2\nd2\n",
            ),
            (
                r#"fun lab(inout r: R, s: String): Unit { r.n += 1; println(s) }
fun main() { val o = O(K(mutableListOf(r(1)), "k"), "s"); lab(&o.k.g[0], o.s); println("${o.k.g[0].n}") }"#,
                "s\n2\nd2\n",
            ),
            (
                r#"class T(var k: K, var s: String) { inout fun go(): Unit { k.g[0].label(s) } }
fun main() { var o = T(K(mutableListOf(r(1)), "k"), "s"); o.go(); println("${o.k.g[0].n}") }"#,
                "s\n2\nd2\n",
            ),
            (
                r#"class N(val o: O, val t: String)
fun main() { val o = N(O(K(mutableListOf(r(1)), "k"), "s"), "t"); o.o.k.g[0].label(o.t); println("${o.o.k.g[0].n}") }"#,
                "t\n2\nd2\n",
            ),
            (
                r#"fun main() { val o = O(K(mutableListOf(r(1), r(2)), "k"), "s"); for (i in 0..<2) { o.k.g[i].label(o.s) }; for (x in o.k.g) { println("${x.n}") } }"#,
                "s\ns\n2\n3\nd3\nd2\n",
            ),
            (
                r#"fun lab(inout r: R, s: String, inout q: R): Unit { r.n += 1; q.n += 5; println(s) }
fun main() { val o = O(K(mutableListOf(r(1), r(2)), "k"), "s"); lab(&o.k.g[0], o.s, &o.k.g[1]); println("${o.k.g[0].n}") }"#,
                "s\n2\nd7\nd2\n",
            ),
            (
                r#"class Y(var a: R, var s: String)
class YY(var y: Y, var t: String)
fun lab(inout r: R, s: String): Unit { r.n += 1; println(s) }
fun f(inout o: YY): Unit { lab(&o.y.a, o.t); o.y.a.label(o.t) }
fun main() { var o = YY(Y(r(1), "s"), "t"); f(&o); println("${o.y.a.n}") }"#,
                "t\nt\n3\nd3\n",
            ),
            (
                r#"class Y(var a: R, var s: String)
class YY(var y: Y, var t: String)
fun main() { var o = YY(Y(r(1), "s"), "t"); o.y.a.label(o.t); println("${o.y.a.n}") }"#,
                "t\n2\nd2\n",
            ),
            (
                r#"class Y(var a: R, var s: String)
fun main() { var o = Y(r(1), "s"); o.a.label(o.s); println("${o.a.n}") }"#,
                "s\n2\nd2\n",
            ),
            (
                r#"class Y(var a: R, var s: String)
class YY(var y: Y, var t: String)
fun lab(inout r: R, s: String): Unit { r.n += 1; println(s) }
fun main() { var o = YY(Y(r(1), "s"), "t"); lab(&o.y.a, o.t); println("${o.y.a.n}") }"#,
                "t\n2\nd2\n",
            ),
        ],
    );
    rejected(
        CHAINS,
        &[
            (
                r#"fun main() { val o = O(K(mutableListOf(r(1)), "k"), "s"); o.k.g[0].label(o.k.g[0].name) }"#,
                "L0135",
            ),
            (
                r#"fun main() { val o = O(K(mutableListOf(r(1)), "k"), "s"); o.k.g[0].label(o.k.name); println("${o.k.g[0].n}") }"#,
                "UnsupportedNode",
            ),
        ],
    );
}

/// 临时值不是可变 place：给它的字段赋值与 `&mk().a` 一样以 L0134 拒绝。
#[test]
fn fields_of_temporaries_are_not_assignable() {
    both(
        TEMPORARIES,
        &[
            (
                r#"fun main() { val o = V(1); (o).a = 5; println("${o.a}") }"#,
                "5\nd5\n",
            ),
            (
                r#"class M(var v: V) { inout fun g(): Int { return v.a } }
fun main() { val m = M(V(1)); m.v.a = 3; println("${m.v.a}") }"#,
                "3\nd3\n",
            ),
            (
                r#"fun main() { val o = V(1); o.a = (if (true) 3 else 4); println("${o.a}") }"#,
                "3\nd3\n",
            ),
        ],
    );
    rejected(
        TEMPORARIES,
        &[
            (r#"fun main() { mk().a = 5 }"#, "L0134"),
            (r#"fun main() { P(1).x = 5 }"#, "L0134"),
            (r#"fun main() { mh().v.a = 5 }"#, "L0134"),
            (r#"fun main() { mh().p.x = 5 }"#, "L0134"),
            (r#"fun main() { mk().a += 5 }"#, "L0134"),
            (
                r#"fun main() { val o = V(1); (if (true) o else V(2)).a = 5 }"#,
                "L0134",
            ),
            (
                r#"fun main() { val o: V? = null; (o ?: V(4)).a = 5 }"#,
                "L0134",
            ),
            (
                r#"fun main() { val o: P? = null; (o ?: P(4)).x = 5 }"#,
                "L0134",
            ),
            (
                r#"fun main() { val o: V? = V(1); o!!.a = 5; (o)!!.a = 6; println("${o!!.a}") }"#,
                "L0134",
            ),
            (r#"fun main() { inc(&mk().a) }"#, "L0134"),
        ],
    );
}

/// MoveOnly 枚举的整体判等候选借用两侧，主体存活到最后一次比较。
#[test]
fn move_only_enums_compare_whole_candidates() {
    both(
        ENUMS,
        &[
            (
                r#"fun main() { val s = F.On("a"); val o = F.On("a"); when (s) { o -> println("y"); else -> println("n") } }"#,
                "y\n",
            ),
            (
                r#"fun main() { val s = F.On("a"); val o = F.Off; when (s) { o, mk("a") -> println("y"); mk("b") -> println("z"); else -> println("n") }; println(if (s == o) "y" else "n") }"#,
                "mka\ny\nn\n",
            ),
            (
                r#"fun f(s: F, o: F): Int = when (s) { o -> 1; F.Off -> 2; else -> 3 }
fun main() { println("${f(F.On("a"), F.On("a"))}${f(F.Off, F.On("a"))}${f(F.Two(1,"x"), F.On("a"))}${f(F.Two(1,"x"), F.Two(1,"x"))}") }"#,
                "1231\n",
            ),
            (
                r#"fun main() { when (mk("a")) { mk("b") -> println("b"); mk("a") -> println("a"); else -> println("n") } }"#,
                "mka\nmkb\nmka\na\n",
            ),
            (
                r#"fun main() { val s = F.On("a"); val o = F.On("a"); when (s) { is F.On -> println(s.text); o -> println("y"); else -> println("n") } }"#,
                "a\n",
            ),
            (
                r#"fun main() { val s = F.On("a"); println(when (s) { F.On("b") -> "b"; F.On("a") -> "a"; else -> "n" }) }"#,
                "a\n",
            ),
            (
                r#"class P(var n: Int) { deinit() { println("d${n}") } }
fun main() { val s = mk("a"); val o = mk("b"); println("x"); when (s) { o -> println("y"); mk("a") -> println("z") ; else -> println("n") }; println("e") }"#,
                "mka\nmkb\nx\nmka\nz\ne\n",
            ),
            (
                r#"fun f(own s: F, own o: F): F { when (s) { o -> return s; is F.On -> { return o }; else -> println("n") }; return mk("q") }
fun main() { val r = f(mk("a"), mk("b")); println(if (r == F.On("b")) "ok" else "no") }"#,
                "mka\nmkb\nok\n",
            ),
            (
                r#"fun main() { var i = 0; while (i < 3) { i += 1; val s = mk("${i}"); val o = mk("2"); when (s) { o -> break; F.Off -> println("off"); else -> println("n${i}") } }; println("${i}") }"#,
                "mk1\nmk2\nn1\nmk2\nmk2\n2\n",
            ),
            (
                r#"fun f(s: String): Int { val o = F.On("a"); val t = F.On(s.clone()); when (t) { (o) -> return 1; F.Off, F.Two(1, "a") -> return 2; else -> return 3 } }
fun main() { println("${f("a")}${f("b")}") }"#,
                "13\n",
            ),
            (
                r#"fun main() { val s = F.On("a"); val o = F.On("a"); when (s) { o -> println(if (s == o) "both" else "?"); else -> println("n") } }"#,
                "both\n",
            ),
            (
                r#"fun f(s: String): Int { val o = F.On("a"); val t = F.On(s.clone()); when ((t)) { ((o)), (F.On("b")) -> return 1; else -> return 3 } }
fun main() { println("${f("a")}${f("b")}${f("c")}") }"#,
                "113\n",
            ),
            (
                r#"class P(var n: Int) { deinit() { println("d${n}") } }
enum class H { A(xs: MutableList<Int>, s: String), B }
fun main() { val s = H.A(mutableListOf(1), "x"); val o = H.A(mutableListOf(1), "x"); when (s) { o -> println("y"); else -> println("n") } }"#,
                "y\n",
            ),
            (
                r#"fun f(): Result<F, String> = Err("bad")
fun g(): Result<Int, String> { val s = mk("a"); when (s) { f()? -> println("y"); else -> println("n") }; return Ok(1) }
fun main() { when (g()) { is Ok -> println("ok"); is Err -> println("err") } }"#,
                "mka\nerr\n",
            ),
        ],
    );
    rejected(
        ENUMS,
        &[
            (
                r#"fun g(own s: F): F = s
fun main() { val s = mk("a"); when (s) { g(s) -> println("y"); else -> println("n") } }"#,
                "L0135",
            ),
            (
                r#"fun f(inout s: F, o: F): Unit { when (s) { o -> println("y"); else -> println("n") } }
fun main() { var s = mk("a"); f(&s, F.Off) }"#,
                "UnsupportedNode",
            ),
            (
                r#"class C(var f: F)
fun main() { val c = C(F.On("a")); val o = F.On("a"); when (c.f) { o -> println("y"); else -> println("n") } }"#,
                "UnsupportedNode",
            ),
        ],
    );
}

/// 判空后的 `inout` 容器：元素作共享接收者，`when` 的非空分支改写（SPEC-1575 接通）。
#[test]
fn inout_nullable_neighbours_read_and_mutate() {
    both(
        RECORDS,
        &[
            (
                r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { println("${g[0].get()}") } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g) }"#,
                "1\nd1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>?): Unit { when (g) { null -> println("n"); else -> { g.add(r(2)); println("${g.size}") } } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1)); f(&g); println("e") }"#,
                "2\ne\nd2\nd1\n",
            ),
        ],
    );
}

/// 十六层嵌套的循环、判空与候选仍按层线性编译；时限只排除逐层翻倍，机器繁忙时也不误报。
#[test]
fn sixteen_nested_levels_compile_in_linear_time() {
    let mut loops = "ap({ m += 1; s = s + \"x\" })".to_owned();
    let mut tests = "g.n += 1".to_owned();
    let mut arms = "0".to_owned();
    for level in 0..16 {
        loops = format!("for (i{level} in 0..<1) {{ {loops}; ap({{ m += {level} }}) }}");
        tests = format!("if (g != null) {{ g.n += {level}; {tests} }}");
        arms = format!("when (a) {{ b -> {level}; else -> {arms} }}");
    }
    let source = format!(
        r#"{CLOSURES}enum class F {{ On(text: String), Off }}
fun f(inout g: P?): Unit {{ {tests} }}
fun h(a: F, b: F): Int = {arms}
fun main() {{ var m = 0; var s = ""; {loops}; println("${{m}} ${{s}}"); var g: P? = P(1); f(&g); println("${{h(F.On("a"), F.On("a"))}} ${{h(F.Off, F.On("a"))}}") }}
"#
    );
    let started = std::time::Instant::now();
    assert_both_native_entries(&source, b"242 xx\n15 0\nd122\n");
    assert!(started.elapsed().as_secs() < 300, "{:?}", started.elapsed());
}
