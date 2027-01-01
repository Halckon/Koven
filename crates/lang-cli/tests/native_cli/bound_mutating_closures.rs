//! SPEC-1570（ADR-0036）：绑定到局部的可写闭包、被调函数不使用的可写回调，以及没有私有 worker 证明的可写
//! 回调，都经根变量的持久槽执行。每例都跑单文件与项目两个入口；期望输出含 `deinit`，因此同时固定析构次序
//! 与次数。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const PRELUDE: &str = r#"class P(var n: Int) { deinit() { println("d${n}") } }
class Q(var n: Int)
enum class E { A(x: Int), B }
enum class M { A(p: P), B }
fun ap(f: () -> Unit): Unit { f(); f() }
fun ap0(f: () -> Unit): Unit { }
fun ap1(f: () -> Unit): Unit { f() }
fun apn(n: Int, f: (Int) -> Unit): Unit { for (i in 0..<n) { f(i) } }
fun hop(f: () -> Unit): Unit { ap(f); f() }
fun rd(p: P): Int { return p.n }
fun tk(own p: P): Unit { println("t${p.n}") }
fun no(n: Int): Int? { return if (n > 0) n else null }
fun inc(inout n: Int): Unit { n += 1 }
"#;

/// 每例的正文与期望输出；两个入口的结果都要一致。
fn both(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{PRELUDE}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{PRELUDE}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

/// 绑定到局部的可写闭包：标量、String、对象、容器、枚举及可空形式。旧值每次改写时恰好析构一次。
#[test]
fn bound_writers_update_each_kind_of_root() {
    both(&[
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; add(); add(); println("${c}") }"#,
            "2\n",
        ),
        (
            r#"fun main() { var c = 0; val add: (Int) -> Int = { n -> c += n; c }; println("${add(2)}"); println("${add(5)}"); println("${c}") }"#,
            "2\n7\n7\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "x" }; f(); f(); println(s) }"#,
            "axx\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(p.n + 1) }; f(); f(); println("${p.n}") }"#,
            "d1\nd2\n3\nd3\n",
        ),
        (
            r#"fun main() { var xs = mutableListOf(P(1)); val f = { xs = mutableListOf(P(2), P(3)) }; f(); println("${xs.size}") }"#,
            "d1\n2\nd3\nd2\n",
        ),
        (
            r#"fun main() { var e = E.B; val f = { e = E.A(4) }; f(); println(when (e) { is E.A -> "A"; E.B -> "B" }) }"#,
            "A\n",
        ),
        (
            r#"fun main() { var m = M.A(P(1)); val f = { m = M.A(P(2)) }; f(); println("z"); when (m) { is M.A -> println("A"); is M.B -> println("B") } }"#,
            "d1\nz\nA\nd2\n",
        ),
        (
            r#"fun main() { var p: P? = null; val f = { p = P(2) }; f(); println("${p?.n ?: 0}"); }"#,
            "2\nd2\n",
        ),
        (
            r#"fun main() { var p: P? = P(1); val f = { p = null }; f(); println("z"); if (p == null) { println("n") } }"#,
            "d1\nz\nn\n",
        ),
        (
            r#"fun main() { var n: Int? = null; val f = { n = 3 }; f(); println("${n ?: 0}") }"#,
            "3\n",
        ),
        (
            r#"fun main() { var s: String? = "q"; val f = { s = null }; f(); println(s ?: "none") }"#,
            "none\n",
        ),
        (
            r#"fun main() { var r: Result<P, String> = Result.Ok(P(1)); val f = { r = Result.Err("x") }; f(); println(when (r) { is Ok -> "ok"; is Err -> "err" }) }"#,
            "d1\nerr\n",
        ),
        (
            r#"fun main() { var b = Rc(P(1)); val f = { b = Rc(P(2)) }; f(); println("${b.value.n}") }"#,
            "d1\n2\nd2\n",
        ),
        (
            r#"fun main() { var m = mapOf("a" to 1); val f = { m = mapOf("b" to 2, "c" to 3) }; f(); println("${m.size}"); for ((k, v) in m) { println("${k}${v}") } }"#,
            "2\nb2\nc3\n",
        ),
        (
            r#"fun main() { var a = arrayOf(1, 2); val f = { a = arrayOf(3) }; f(); println("${a.size} ${a[0]}"); a[0] = 7; println("${a[0]}") }"#,
            "1 3\n7\n",
        ),
        (
            r#"value class V(val a: Int, val b: Int)
fun main() { var v = V(1, 2); val f = { v = V(v.b, v.a + 1) }; f(); f(); println("${v.a} ${v.b}") }"#,
            "2 3\n",
        ),
        (
            r#"value class W(var r: P)
fun main() { var w = W(P(1)); val f = { w = W(P(2)) }; f(); println("${w.r.n}") }"#,
            "d1\n2\nd2\n",
        ),
        (
            r#"fun main() { var b = false; val f = { b = !b }; f(); println("${b}"); if (b) { f2(b) } }
fun f2(b: Boolean): Unit { println("t") }"#,
            "true\nt\n",
        ),
        (
            r#"fun main() { var d = 1.5; val f = { d = d * 2.0 }; f(); f(); println("${d}") }"#,
            "6.0\n",
        ),
    ]);
}

/// Same ordinary persistent-root writer as the Double capture above, using Float32.
#[test]
#[ignore = "CL03 Float32 captured writer, explicit serialized dual-entry acceptance"]
fn bound_float_writer_updates_its_root_both_entries() {
    both(&[(
        r#"fun main() { var d = 1.5f; val f = { d = d * 2.0f }; f(); f(); println("${d}") }"#,
        "6.0\n",
    )]);
}

/// 一个闭包可写、只读混合捕获多个根；先后形成的闭包各自独占一段时间。
#[test]
fn one_closure_mixes_writable_and_shared_captures() {
    both(&[
        (
            r#"fun main() { var a = 0; var b = 1; val k = 10; val f = { a = a + b + k; b += 1 }; f(); f(); println("${a} ${b} ${k}") }"#,
            "23 3 10\n",
        ),
        (
            r#"fun main() { var a = 0; val s = "abc"; val q = P(7); val f = { a = a + s.length + q.n }; f(); f(); println("${a} ${s} ${q.n}") }"#,
            "20 abc 7\nd7\n",
        ),
        (
            r#"fun main() { var a = 1; var s = "x"; var p = P(1); val f = { a += 1; s = s + "y"; p = P(a) }; f(); ap(f); println("${a} ${s} ${p.n}") }"#,
            "d1\nd2\nd3\n4 xyyy 4\nd4\n",
        ),
        (
            r#"fun main() { var c = 0; val add: (Int) -> Int = { n -> c += n; c * 2 }; println("${add(2)}"); println("${add(3)}"); println("${c}") }"#,
            "4\n10\n5\n",
        ),
        (
            r#"fun main() { var p = P(1); val q = P(2); val f = { p = P(p.n + q.n) }; ap(f); println("${p.n}") }"#,
            "d1\nd3\n5\nd2\nd5\n",
        ),
        (
            r#"fun main() { var c = 0; val a = { c += 1 }; a(); val b = { c += 2 }; b(); b(); println("${c}") }"#,
            "5\n",
        ),
        (
            r#"fun main() { var c = 0; val f = { c += 1 }; f(); inc(&c); c += 10; val g = { c *= 2 }; g(); g(); println("${c}") }"#,
            "48\n",
        ),
        (
            r#"fun main() { var c = 0; val f = { c += 1 }; f(); ap({ c += 5 }); println("${c}") }"#,
            "11\n",
        ),
        (
            r#"fun main() { var c = 0; val f = { c += 1 }; f(); val g = f; g(); println("${c}") }"#,
            "2\n",
        ),
        (
            r#"fun main() { var c = 0; val a = { c += 1 }; val g = P(1); val b = { println("${g.n}") }; a(); b(); a(); println("${c}") }"#,
            "1\n2\nd1\n",
        ),
        (
            r#"fun main() { var p = P(1); var q = P(2); val f = { p = P(3); q = P(4) }; f(); val t = p; p = q; q = t; println("${p.n} ${q.n}") }"#,
            "d1\nd2\n4 3\nd3\nd4\n",
        ),
    ]);
}

/// 绑定后的闭包传给借用形参（可多次、可再转交），之后仍可直接调用。
#[test]
fn a_bound_writer_is_lent_and_then_called_again() {
    both(&[
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; ap(add); add(); println("${c}") }"#,
            "3\n",
        ),
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; ap(add); ap(add); println("${c}") }"#,
            "4\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(p.n + 1) }; ap(f); hop(f); f(); println("${p.n}") }"#,
            "d1\nd2\nd3\nd4\nd5\nd6\n7\nd7\n",
        ),
        (
            r#"fun main() { var c = 0; val add: (Int) -> Unit = { n -> c += n }; apn(4, add); add(10); println("${c}") }"#,
            "16\n",
        ),
        (
            r#"fun <T> gg(x: T, f: (T) -> Unit): Unit { f(x); f(x) }
fun main() { var c = 0; val f: (Int) -> Unit = { n -> c += n }; gg(4, f); println("${c}"); gg(1, { n -> c += n }); println("${c}") }"#,
            "8\n10\n",
        ),
        (
            r#"class H { fun go(f: () -> Unit): Unit { f(); f() } }
fun main() { var c = 0; val h = H(); val f = { c += 1 }; h.go(f); h.go({ c += 1 }); println("${c}") }"#,
            "4\n",
        ),
        (
            r#"fun two(f: () -> Unit, g: () -> Unit): Unit { f(); g(); f() }
fun main() { var c = 0; val a = { c += 1 }; two(a, a); println("${c}") }"#,
            "3\n",
        ),
        (
            r#"fun two(f: () -> Unit, g: () -> Unit): Unit { f(); g(); f() }
fun main() { var c = 0; var d = 0; two({ c += 1 }, { d += 5 }); println("${c} ${d}") }"#,
            "2 5\n",
        ),
        (
            r#"fun two(f: () -> Unit, g: () -> Unit): Unit { f(); g(); f() }
fun main() { var c = 0; val a = { c += 1 }; var d = 0; val b = { d += c0() }; two(a, b); println("${c} ${d}") }
fun c0(): Int = 3"#,
            "2 3\n",
        ),
        (
            r#"fun aps(f: () -> Unit): String { f(); return "r" }
fun main() { var c = 1; println(aps({ c = 5 })); println("${c}") }"#,
            "r\n5\n",
        ),
        (
            r#"fun aps(f: () -> String): String { return f() }
fun main() { var c = 1; println(aps({ c += 1; "r${c}" })); println("${c}") }"#,
            "r2\n2\n",
        ),
        (
            r#"fun app(f: () -> P): P { return f() }
fun main() { var c = 1; val q = app({ c += 1; P(c) }); println("${q.n} ${c}") }"#,
            "2 2\nd2\n",
        ),
        (
            r#"fun main() { var c = 0; val xs = List<Int>(3, { i -> c += i; c }); println("${xs[2]} ${c}") }"#,
            "3 3\n",
        ),
    ]);
}

/// 分支、循环内绑定与调用；某条路径不再使用闭包时先释放它，根变量随即可读写。
#[test]
fn writers_live_inside_control_flow() {
    both(&[
        (
            r#"fun main() { var c = 0; if (c == 0) { val add = { c += 1 }; add(); add() }; println("${c}") }"#,
            "2\n",
        ),
        (
            r#"fun main() { var c = 0; for (i in 0..<3) { val add = { c += i }; add(); add() }; println("${c}") }"#,
            "6\n",
        ),
        (
            r#"fun main() { var p = P(0); for (i in 1..<3) { val f = { p = P(p.n + i) }; f(); f() }; println("${p.n}") }"#,
            "d0\nd1\nd2\nd4\n6\nd6\n",
        ),
        (
            r#"fun main() { for (i in 0..<2) { var p = P(i); val f = { p = P(p.n + 10) }; f(); println("${p.n}") } }"#,
            "d0\n10\nd10\nd1\n11\nd11\n",
        ),
        (
            r#"fun g(b: Boolean): Unit { var c = 0; val add = { c += 1 }; if (b) { add(); add() } else { c = 7; println("e${c}") }; c += 100; println("${c}") }
fun main() { g(true); g(false) }"#,
            "102\ne7\n107\n",
        ),
        (
            r#"fun g(b: Boolean): Unit { var p = P(1); val f = { p = P(2) }; if (b) { f() } else { println("e${p.n}"); p = P(5) }; println("${p.n}") }
fun main() { g(true); g(false) }"#,
            "d1\n2\nd2\ne1\nd1\n5\nd5\n",
        ),
        (
            r#"fun g(i: Int): Int { var c = 0; val add = { c += i }; when (i) { 0 -> add(); 1 -> { add(); add() }; else -> println("else") }; return c }
fun main() { println("${g(0)} ${g(1)} ${g(5)}") }"#,
            "else\n0 2 0\n",
        ),
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; var i = 0; while (i < 3) { add(); i += 1 }; println("${c}") }"#,
            "3\n",
        ),
        (
            r#"fun main() { var p = P(1); if (p.n == 1) { val f = { p = P(9) }; f() } else { println("e") }; p = P(4); println("${p.n}") }"#,
            "d1\nd9\n4\nd4\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(p.n * 2) }; for (i in 0..<3) { f() }; println("${p.n}") }"#,
            "d1\nd2\nd4\n8\nd8\n",
        ),
        (
            r#"fun g(b: Boolean): Unit { var c = 0; val f = { c += 1 }; when { b -> { f(); f() }; else -> println("e") }; println("${c}") }
fun main() { g(true); g(false) }"#,
            "2\ne\n0\n",
        ),
        (
            r#"fun g(i: Int): Unit { var p = P(i); val f = { p = P(p.n + 10) }; when (i) { 0 -> f(); 1 -> { p = P(5) } }; println("${p.n}") }
fun main() { g(0); g(1); g(2) }"#,
            "d0\n10\nd10\nd1\n5\nd5\n2\nd2\n",
        ),
        (
            r#"fun g(e: E): Unit { var c = 0; val f = { c += 1 }; when (e) { is E.A -> f(); is E.B -> println("b") }; println("${c}") }
fun main() { g(E.A(1)); g(E.B) }"#,
            "1\nb\n0\n",
        ),
        (
            r#"fun g(s: String): Unit { var c = 0; val f = { c += 1 }; when (s) { "a" -> f(); "b" -> { f(); f() }; else -> {} }; println("${c}") }
fun main() { g("a"); g("b"); g("c") }"#,
            "1\n2\n0\n",
        ),
        (
            r#"fun g(b: Boolean): Int { var c = 1; val f = { c += 1 }; val r = if (b) { f(); 5 } else { c = 9; 6 }; return r + c }
fun main() { println("${g(true)} ${g(false)}") }"#,
            "7 15\n",
        ),
        (
            r#"fun g(n: Int?): Unit { var c = 0; val f = { c += 1 }; when (n) { null -> f(); 3 -> { f(); f() }; else -> println("e") }; println("${c}") }
fun main() { g(null); g(3); g(4) }"#,
            "1\n2\ne\n0\n",
        ),
    ]);
}

/// return、break、continue 与 ? 提前离开时，闭包与根变量各析构一次。
#[test]
fn early_exits_close_each_root_once() {
    both(&[
        (
            r#"fun g(n: Int): Int { var p = P(1); val f = { p = P(p.n + 1) }; for (i in 0..<9) { f(); if (i == n) { return i } }; return p.n }
fun main() { println("${g(1)}"); println("${g(20)}") }"#,
            "d1\nd2\nd3\n1\nd1\nd2\nd3\nd4\nd5\nd6\nd7\nd8\nd9\nd10\n10\n",
        ),
        (
            r#"fun main() { for (i in 0..<4) { var p = P(i); val f = { p = P(p.n + 10) }; if (i == 1) { continue }; f(); if (i == 2) { break }; f() } }"#,
            "d0\nd10\nd20\nd1\nd2\nd12\n",
        ),
        (
            r#"fun rs(n: Int): Result<Int, String> { return if (n > 0) Result.Ok(n) else Result.Err("e") }
fun g(n: Int): Result<Int, String> { var p = P(1); val f = { p = P(p.n + 1) }; f(); val x = rs(n)?; f(); return Result.Ok(x + p.n) }
fun main() { when (g(1)) { is Ok -> println("ok"); is Err -> println("err") }; when (g(0)) { is Ok -> println("ok"); is Err -> println("err") } }"#,
            "d1\nd2\nd3\nok\nd1\nd2\nerr\n",
        ),
        (
            r#"fun g(): Int { var p: P? = P(1); val f = { p = P(2) }; f(); val q = p ?: return 0; return q.n }
fun main() { println("${g()}") }"#,
            "d1\nd2\n2\n",
        ),
        (
            r#"fun g(b: Boolean): Int { var p = P(1); val f = { p = P(p.n + 1) }; if (b) { f(); return p.n }; f(); f(); return p.n }
fun main() { println("${g(true)}"); println("${g(false)}") }"#,
            "d1\nd2\n2\nd1\nd2\nd3\n3\n",
        ),
        (
            r#"fun main() { var p = P(0); var i = 0; while (true) { val f = { p = P(p.n + 1) }; f(); i += 1; if (i == 2) { continue }; if (i == 4) { break }; println("i${i}") }; println("${p.n}") }"#,
            "d0\ni1\nd1\nd2\ni3\nd3\n4\nd4\n",
        ),
        (
            r#"fun main() { for (i in 0..<3) { var p = P(i); val f = { p = P(p.n + 10) }; if (i == 1) { continue }; f(); if (i == 2) { break }; println("${p.n}") }; println("z") }"#,
            "d0\n10\nd10\nd1\nd2\nd12\nz\n",
        ),
        (
            r#"fun main() { var p = P(1); val f: (Boolean) -> Int = { b -> if (b) { return 0 }; p = P(2); 1 }; println("${f(true)}"); println("${f(false)}") }"#,
            "0\nd1\n1\nd2\n",
        ),
        (
            r#"fun main() { var p = P(1); val f: (Boolean) -> Unit = { b -> if (b) { p = P(2); return }; p = P(3); println("t") }; f(true); f(false); println("${p.n}") }"#,
            "d1\nd2\nt\n3\nd3\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { for (i in 0..<3) { if (i == 1) { break }; p = P(p.n + 1) }; p.n + 0 }; println("${f()}"); f(); println("${p.n}") }"#,
            "d1\n2\nd2\n3\nd3\n",
        ),
        (
            r#"fun main() { var c = 0; val f = { c += 1; if (c > 1) { c = 50 }; c += 0 }; f(); f(); println("${c}") }"#,
            "50\n",
        ),
    ]);
}

/// 闭包结束后，根变量照常移走、返回、重新赋值、逐元素改写、判空与再次捕获。
#[test]
fn roots_stay_ordinary_bindings_after_the_closure() {
    both(&[
        (
            r#"fun main() { var p = P(1); val f = { p = P(2) }; f(); tk(p); println("z") }"#,
            "d1\nt2\nd2\nz\n",
        ),
        (
            r#"fun g(): P { var p = P(1); val f = { p = P(2) }; f(); return p }
fun main() { val q = g(); println("${q.n}") }"#,
            "d1\n2\nd2\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(2) }; f(); p = P(3); println("${p.n}"); val h = { p = P(4) }; h(); println("${p.n}") }"#,
            "d1\nd2\n3\nd3\n4\nd4\n",
        ),
        (
            r#"fun main() { var xs = mutableListOf(1); val f = { xs = mutableListOf(2, 3) }; f(); xs.add(9); for (x in xs) { println("${x}") }; println("${xs[2]}") }"#,
            "2\n3\n9\n9\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "b" }; f(); println("${s.length}"); val t = s; println(t) }"#,
            "2\nab\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(2) }; f(); println("${rd(p)}"); p.n += 4; println("${p.n}") }"#,
            "d1\n2\n6\nd6\n",
        ),
        (
            r#"fun main() { var p: P? = P(1); val f = { p = P(2) }; f(); println("${p?.n ?: 0}"); tk(p ?: P(9)) }"#,
            "d1\n2\nt2\nd2\n",
        ),
        (
            r#"fun main() { var c = 0; val f = { c += 1 }; println("${c}") }"#,
            "0\n",
        ),
        (
            r#"fun main() { var m = M.A(P(1)); val f = { m = M.A(P(2)) }; f(); when (m) { is M.A -> println("A"); is M.B -> println("B") }; when (m) { is M.A -> println("A"); is M.B -> println("B") } }"#,
            "d1\nA\nA\nd2\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "b" }; f(); when (s) { "ab" -> println("y"); else -> println("n") } }"#,
            "y\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "b" }; f(); when (s) { "ab" -> println("y"); else -> println("n") }; println(s) }"#,
            "y\nab\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p = P(9) }; println("z") }"#,
            "z\nd1\n",
        ),
        (
            r#"fun main() { var q: Q? = Q(1); val f = { q = null }; f(); println(if (q == null) "n" else "y") }"#,
            "n\n",
        ),
        (
            r#"fun main() { var p: P? = P(1); val f = { val m = p?.n ?: 0; p = P(m + 1) }; f(); f(); println("${p?.n ?: 0}") }"#,
            "d1\nd2\n3\nd3\n",
        ),
        (
            r#"fun main() { var n: Int? = 1; val f = { n = (n ?: 0) + 1 }; f(); f(); println("${n ?: 0}") }"#,
            "3\n",
        ),
        (
            r#"fun main() { var p = P(1); val q = P(7); val f = { p = P(p.n + 1) }; f(); println("${rd(p) + rd(q)}"); p = q; println("${p.n}") }"#,
            "d1\n9\nd2\n7\nd7\n",
        ),
        (
            r#"fun main() { var p = P(1); val f = { val old = p.n; p = P(old + 1); old }; println("${f() + f()}"); println("${p.n}") }"#,
            "d1\nd2\n3\n3\nd3\n",
        ),
        (
            r#"fun g(): String { var s = "a"; val f = { s = s + "b" }; f(); return s }
fun main() { println(g()) }"#,
            "ab\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "b" }; f(); println("<${s}>"); val n = s.length; f2(s); println("${n}") }
fun f2(s: String): Unit { println(s) }"#,
            "<ab>\nab\n2\n",
        ),
        (
            r#"fun main() { var p = P(1); val q = P(1); val f = { p = P(2) }; f(); val b = move { println("${p.n}") }; b(); println("z") }"#,
            "d1\n2\nz\nd2\nd1\n",
        ),
        (
            r#"fun main() { var c = 1; val f = { c += 1 }; f(); val b = move { c + 1 }; println("${b()} ${c}") }"#,
            "3 2\n",
        ),
    ]);
}

/// 被调函数不使用形参、闭包体内再形成只读闭包，以及可写闭包读 this 的字段。
#[test]
fn unused_formals_and_nested_readers_use_the_same_environment() {
    both(&[
        (
            r#"fun main() { var p = P(1); ap0({ p = P(5) }); println("${p.n}") }"#,
            "1\nd1\n",
        ),
        (
            r#"fun main() { var c = 1; ap0({ c = 5 }); println("${c}") }"#,
            "1\n",
        ),
        (
            r#"class K(val k: Int) { fun go(): Int { var m = 0; ap({ m += k }); return m } }
fun main() { println("${K(4).go()}") }"#,
            "8\n",
        ),
        (
            r#"class K(val k: Int) { fun go(): Int { var m = 0; val f = { m += k }; f(); return m } }
fun main() { println("${K(4).go()}") }"#,
            "4\n",
        ),
        (
            r#"fun main() { var m = 1; val f = { val g = { m + 1 }; m = g() }; f(); f(); println("${m}") }"#,
            "3\n",
        ),
        (
            r#"fun main() { var m = 1; ap({ val g: (Int) -> Int = { n -> n * 2 }; m = g(m) }); println("${m}") }"#,
            "4\n",
        ),
        (
            r#"fun main() { var m = 1; val f = { m = m * 2; ap({ println("${m}") }) }; f(); println("${m}") }"#,
            "2\n2\n2\n",
        ),
        (
            r#"fun main() { var m = M.A(P(1)); val f = { when (m) { is M.A -> println("A"); is M.B -> println("B") }; m = M.B }; f(); f() }"#,
            "A\nd1\nB\n",
        ),
        (
            r#"fun main() { var s = "a"; val f = { s = s + "b"; when (s) { "ab" -> println("y"); else -> println("n") } }; f(); f(); println(s) }"#,
            "y\nn\nabb\n",
        ),
    ]);
}

/// 槽中的值照常 `replace`、`swap`、逐元素改写与共享，也不影响 `inout` 形参的同类写法。
#[test]
fn slots_accept_place_operations() {
    both(&[
        (
            r#"fun main() { var p = P(1); val f = { p = P(2) }; f(); val o = replace(&p, P(3)); println("${o.n} ${p.n}") }"#,
            "d1\n2 3\nd2\nd3\n",
        ),
        (
            r#"fun main() { var p = P(1); var q = P(5); val f = { p = P(2) }; f(); swap(&p, &q); println("${p.n} ${q.n}") }"#,
            "d1\n5 2\nd2\nd5\n",
        ),
        (
            r#"class H(var p: P)
fun main() { var h = H(P(1)); val f = { h = H(P(2)) }; f(); val o = replace(&h.p, P(3)); println("${o.n} ${h.p.n}"); h.p = P(4); println("${h.p.n}") }"#,
            "d1\n2 3\nd3\n4\nd2\nd4\n",
        ),
        (
            r#"fun main() { var a = arrayOf(1, 2); val f = { a = arrayOf(3, 4) }; f(); a[0] = 7; a[1] += 2; println("${a[0]} ${a[1]}"); swap(&a[0], &a[1]); println("${a[0]}") }"#,
            "7 6\n6\n",
        ),
        (
            r#"fun main() { var a = mutableListOf(P(1)); val f = { a = mutableListOf(P(3), P(4)) }; f(); a[0] = P(7); println("${a[0].n}") }"#,
            "d1\nd3\n7\nd4\nd7\n",
        ),
        (
            r#"fun main() { var c = 1; var d = 2; val f = { c += 1 }; f(); swap(&c, &d); println("${c} ${d}"); val o = replace(&c, 9); println("${c} ${o}") }"#,
            "2 2\n9 2\n",
        ),
        (
            r#"fun h(inout b: Rc<P>): Unit { b = Rc(P(2)); println("${b.value.n}"); val c = b.share(); println("${c.value.n}") }
fun main() { var b = Rc(P(1)); h(&b); println("${b.value.n}") }"#,
            "d1\n2\n2\n2\nd2\n",
        ),
        (
            r#"fun main() { var b = Rc(P(1)); val f = { b = Rc(P(2)); println("${b.value.n}") }; f(); val c = b.share(); println("${b.value.n} ${c.value.n}") }"#,
            "d1\n2\n2 2\nd2\n",
        ),
    ]);
}

/// 只读闭包同样可以只在 `when` 的部分分支里使用。
#[test]
fn shared_closures_end_at_when_branches() {
    both(&[
        (
            r#"fun main() { val i = 1; val add = { println("i${i}") }; when (i) { 0 -> add(); else -> println("else") } }"#,
            "else\n",
        ),
        (
            r#"fun g(j: Int): Unit { val i = 1; val add = { println("i${i}") }; when { j == 0 -> { add() }; j == 1 -> { add(); add() }; else -> println("else") } }
fun main() { g(0); g(1); g(2) }"#,
            "i1\ni1\ni1\nelse\n",
        ),
        (
            r#"fun g(b: Boolean): Unit { val i = 1; val add = { println("i${i}") }; when (b) { true -> add(); false -> println("no") } }
fun main() { g(true); g(false) }"#,
            "i1\nno\n",
        ),
    ]);
}

/// 闭包存活期间外部读写根变量（L0135），以及闭包离开根变量的作用域（L0137），仍在编译期拒绝。
#[test]
fn conflicting_uses_and_escapes_stay_rejected() {
    rejected(&[
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; println("${c}"); add() }"#,
            "L0135",
        ),
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; c = 4; add() }"#,
            "L0135",
        ),
        (
            r#"fun main() { var c = 0; val a = { c += 1 }; val b = { c += 2 }; a(); b() }"#,
            "L0135",
        ),
        (
            r#"fun main() { var c: Long = 1L; val f = { c = c * 2L }; f(); val d = c; f(); println("${c} ${d}") }"#,
            "L0135",
        ),
        (
            r#"fun main() { var p: P? = P(1); val f = { p = P(2) }; if (p != null) { println("in") }; f(); if (p != null) { println("y") } }"#,
            "L0135",
        ),
        (
            r#"fun g(): () -> Unit { var c = 0; val add = { c += 1 }; return add }
fun main() { g() }"#,
            "L0137",
        ),
        (
            r#"fun tkf(own f: () -> Unit): Unit { f() }
fun main() { var c = 0; val add = { c += 1 }; tkf(add) }"#,
            "L0137",
        ),
        (
            r#"fun g(): () -> Unit { var c = 0; val add = { c += 1 }; return move { add() } }
fun main() { g() }"#,
            "L0137",
        ),
        (
            r#"fun main() { var c = 0; val add = move { c += 1 }; add() }"#,
            "L0135",
        ),
        (
            r#"fun main() { var c = 0; val add = { c += 1 }; val h = { add() }; h(); h(); println("${c}") }"#,
            "L0135",
        ),
        (
            r#"fun main() { var p = P(1); val f = { p.n = p.n + 1 }; f() }"#,
            "captured bindings are immutable in v1 closures",
        ),
        (
            r#"fun main() { var c = 0; val f = { ap({ c += 1 }) }; f(); println("${c}") }"#,
            "captured bindings are immutable in v1 closures",
        ),
        (
            r#"fun go(inout c: Int): Unit { val f = { c += 1 }; f() }
fun main() { var c = 1; go(&c) }"#,
            "captured bindings are immutable in v1 closures",
        ),
    ]);
}

/// 同一词法入口中单个已形成 Int writer 的窄同步 wrapper；禁止重入或逃逸的原门禁不变。
#[test]
fn certified_lexical_int_writer_wrapper_runs_single_and_project() {
    for (source, expected) in [
        (
            "fun main(): Unit { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
            "",
        ),
        (
            r#"fun main(): Unit { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
            "1\n2\n",
        ),
        (
            "fun main() { var number = 7; val write = { number = 11 }; val run = { write(); write() }; run() }",
            "",
        ),
        (
            r#"fun main() { var number = 7; val write = { number += 3; println("${number}") }; val run = { write() }; run() }"#,
            "10\n",
        ),
    ] {
        assert_both_native_entries(source, expected.as_bytes());
    }
}

/// Exact former limitation source; its execution, not build success alone,
/// is the prerequisite to retiring the matching tutorial/manifest row.
#[test]
fn captured_mutating_closure_original_tutorial_runs_single_and_project() {
    assert_both_native_entries(
        r#"fun main(): Unit { var c = 0
    val add = { c += 1
        println("${c}") }
    val twice = { add()
        add() }
    twice() }
"#,
        b"1\n2\n",
    );
}

/// 没有不重叠证明的独占调用保持拒绝：超出窄词法合同的再捕获，以及接收函数值的可写闭包被借出（接收方能在它执行
/// 期间经实参再次进入同一环境）。
#[test]
fn reentrant_uses_of_a_writer_are_rejected() {
    rejected(&[
        (
            r#"fun main() { var c = 0; val f = { c += 1 }; val h = { f(); f() }; h(); println("z") }"#,
            "UnsupportedNode",
        ),
        (
            r#"fun run(f: (() -> Unit) -> Unit): Unit { f({ f({ println("in") }) }) }
fun main() { var c = 0; val f: (() -> Unit) -> Unit = { g -> c += 1; g(); c += 1 }; run(f); println("${c}") }"#,
            "UnsupportedNode",
        ),
    ]);
}

/// 十六层嵌套的循环、分支与可写闭包不逐层翻倍；时限只排除指数增长，机器繁忙时也不误报。
#[test]
fn sixteen_nested_levels_do_not_double_the_work() {
    let mut body = "p = P(p.n + 1)".to_owned();
    for level in 0..16 {
        body = format!(
            "for (i{level} in 0..<1) {{ val f{level} = {{ c += {level}; p = P(p.n + 1) }}; if (i{level} >= 0) {{ f{level}(); {body} }} else {{ f{level}() }} }}"
        );
    }
    let source = format!(
        "{PRELUDE}fun main() {{ var c = 0; var p = P(0); {body}; println(\"${{c}} ${{p.n}}\") }}"
    );
    let started = std::time::Instant::now();
    let mut expected = (0..17).map(|n| format!("d{n}\n")).collect::<String>();
    expected.push_str("120 17\nd17\n");
    assert_both_native_entries(&source, expected.as_bytes());
    assert!(started.elapsed().as_secs() < 300, "{:?}", started.elapsed());
}
