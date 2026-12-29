//! SPEC-1562：闭包与函数值的交付。块尾局部、可空结果与可空形参、直接调用返回的闭包、方法返回
//! 闭包、捕获对象的字段插值；SPEC-1567 加上转交工厂结果、捕获另一个闭包与直接读取结果字段。每例都跑单文件与项目两个入口，并用 `deinit` 输出核对析构次序。
use super::*;

const P: &str = "class P(val n: Int) { deinit() { println(\"~${this.n}\") } }\n";

fn assert_runs(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{P}{body}"), expected);
}

/// 块尾名称把局部移出 lambda：其余局部先逆序析构，交付的值由调用者析构一次。
#[test]
fn a_lambda_tail_moves_its_local_out() {
    assert_runs(
        r#"fun ap(f: (Int) -> P): P = f(2)
fun early(b: Boolean, f: (Boolean) -> P): P = f(b)
fun text(f: (Int) -> String): String = f(2)
fun list(f: () -> List<P>): Int = f().size
fun main(): Unit {
    val k = P(9)
    val r = ap({ x -> val a = P(1); val y = P(x); val c = P(k.n + 1); println("in"); y })
    println("got${r.n}")
    val s = early(true, { b -> val y = P(5); if (b) return P(6); y })
    val t = early(false, { b -> val y = P(7); if (b) return P(8); y })
    println("${s.n}${t.n}")
    println(text({ x -> val y = "c${x}"; y }))
    println("${list({ val z = listOf(P(3), P(4)); println("list"); z })}")
    println("end")
}
"#,
        b"in\n~10\n~1\ngot2\n~5\n67\nc2\nlist\n~4\n~3\n2\nend\n~7\n~6\n~2\n~9\n",
    );
}

/// 结果类型是可空时，块尾局部、`null` 与非空值都装入同一层可空。
#[test]
fn a_lambda_tail_is_wrapped_for_a_nullable_result() {
    assert_runs(
        r#"fun ap(k: Int, f: (Int) -> P?): Int { val r = f(k)
    if (r == null) return 0
    return r.n }
fun text(f: (Int) -> String?): Unit { println(f(1) ?: "none") }
fun mk(k: Int): P? = if (k == 0) null else P(k)
fun main(): Unit {
    println("${ap(0, { x -> val y = mk(x); y })}")
    println("${ap(3, { x -> val y = mk(x); y })}")
    println("${ap(4, { x -> val y = P(x); y })}")
    text({ x -> val y = "a${x}"; y })
    text({ x -> "b${x}" })
    text({ x -> null })
}
"#,
        b"0\n~3\n3\n~4\n4\na1\nb1\nnone\n",
    );
}

/// 函数值只调用一次；右侧只在结果为空时求值，两侧的自有值各析构一次。
#[test]
fn a_nullable_callback_result_feeds_elvis() {
    assert_runs(
        r#"enum class E { A, B }
fun num(f: () -> Int?): Int = f() ?: -1
fun flag(f: () -> Boolean?): Boolean = f() ?: true
fun case(f: () -> E?): E = f() ?: E.B
fun text(f: () -> String?): String = f() ?: "none"
fun other(): P { println("fallback"); return P(8) }
fun owned(f: (Int) -> P?, k: Int): Int { val p = f(k) ?: other()
    println("p${p.n}")
    return p.n }
fun jump(f: () -> P?): Unit { for (i in 0..<2) { val p = f() ?: continue
    println("i${i}") } }
fun main(): Unit {
    println("${num({ println("once"); 3 })}${num({ null })}${flag({ false })}")
    println("${text({ "t" })}${text({ null })}${case({ null }) == E.B}")
    println("${owned({ x -> if (x == 0) null else P(x) }, 0)}")
    println("${owned({ x -> if (x == 0) null else P(x) }, 2)}")
    jump({ P(1) })
    jump({ null })
}
"#,
        b"once\n3-1false\ntnonetrue\nfallback\np8\n~8\n8\np2\n~2\n2\ni0\n~1\ni1\n~1\n",
    );
}

/// `String?`、列表与含 `String` 的值类作 lambda 形参：实参装入可空层，借用到调用结束。
#[test]
fn a_callback_takes_nullable_parameters() {
    assert_runs(
        r#"value class W(val s: String, val n: Int)
fun text(s: String, f: (String?) -> Int): Int { val t = "loc"
    return f(s) * 1000 + f(t) * 100 + f("a" + "b") * 10 + f(null) }
fun list(f: (List<Int>?) -> Int): Int = f(listOf(1, 2)) * 10 + f(null)
fun value(f: (W?) -> Int): Int = f(W("a", 4)) * 10 + f(null)
fun taken(f: (own String?) -> Int): Int = f("a") * 10 + f(null)
fun item(k: Boolean, f: (P?, Int) -> Int): Int = f(P(4), if (k) return 9 else 2)
fun main(): Unit {
    println("${text("four", { s -> if (s == null) 7 else s.length })}")
    println("${text("four", { when (it) { null -> 5; else -> it.length } })}")
    println("${list({ s -> if (s == null) 0 else s.size })}")
    println("${value({ w -> if (w == null) 1 else w.n })}")
    println("${taken({ s -> if (s == null) 5 else 1 })}")
    println("${item(true, { p, x -> if (p == null) 1 else p.n + x })}")
    println("${item(false, { p, x -> when (p) { null -> 1; else -> p.n + x } })}")
}
"#,
        b"4327\n4325\n20\n41\n15\n~4\n9\n~4\n6\n",
    );
}

/// `mk(a)(b)`：被调用者先求值且只求值一次，闭包环境在该次调用返回后立即析构。
#[test]
fn a_returned_closure_is_invoked_directly() {
    assert_runs(
        r#"fun mk(own p: P): (Int) -> Int = move { b -> println("run"); p.n + b }
fun two(own a: P, own b: P): () -> Unit = move { println("${a.n}${b.n}") }
fun plain(): (Int) -> Int = { x -> x + 1 }
fun joined(own s: String): (String?) -> String = move { t -> s + (if (t == null) "-" else "+") }
fun src(): P { println("src"); return P(1) }
fun arg(): Int { println("arg"); return 2 }
fun main(): Unit {
    println("${mk(src())(arg())}")
    val nested = mk(P(3))(mk(P(4))(5)) + 1
    println("${nested}")
    mk(P(6))(1)
    two(P(7), P(8))()
    println("${plain()(4)}${(plain())(5)}")
    println(joined("a")("b") + joined("c")(null))
    for (i in 0..<2) { if (mk(P(i))(0) == 0) continue
        println("i${i}") }
    println("end")
}
"#,
        b"src\narg\nrun\n~1\n3\nrun\n~4\nrun\n~3\n13\nrun\n~6\n78\n~8\n~7\n56\na+c-\nrun\n~0\nrun\n~1\ni1\nend\n",
    );
}

/// 实参提前离开时调用不发生，已求值的闭包仍恰好析构一次。
#[test]
fn an_abandoned_call_retires_its_returned_closure() {
    assert_runs(
        r#"fun mk(own p: P): (Int) -> Int = move { b -> println("run"); p.n + b }
fun go(b: Boolean): Int = mk(P(1))(if (b) return 9 else 2)
fun looped(b: Boolean): Int { while (true) { val k = mk(P(2))(if (b) break else 2)
        return k }
    return 0 }
fun q(b: Boolean): Result<Int, String> = if (b) Result.Ok(3) else Result.Err("no")
fun tried(b: Boolean): Result<Int, String> { val g = mk(P(3))(q(b)?)
    return Result.Ok(g) }
fun show(r: Result<Int, String>): Unit { when (r) { is Result.Ok -> println("ok"); is Result.Err -> println("err") } }
fun main(): Unit {
    println("${go(true)}")
    println("${go(false)}")
    println("${looped(true)}")
    println("${looped(false)}")
    show(tried(true))
    show(tried(false))
}
"#,
        b"~1\n9\nrun\n~1\n3\n~2\n0\nrun\n~2\n4\nrun\n~3\nok\n~3\nerr\n",
    );
}

/// 普通类、值类、枚举、object、companion、泛型类、接口默认方法与委托的方法都可返回闭包。
#[test]
fn every_kind_of_method_returns_a_closure() {
    assert_runs(
        r#"class C(val k: Int) {
    fun go(): () -> Int { val d = this.k
        return move { d } }
    fun again(): Int { val f = this.go()
        return f() + go()() }
    fun plain(): (Int) -> Int = { x -> x + 1 }
    companion { fun mk(a: Int): (Int) -> Int = move { x -> a * x } }
}
value class V(val a: Int) { fun go(): () -> Int { val d = this.a
    return move { d } } }
enum class E { A, B; fun go(): () -> Int { val d = when (this) { E.A -> 1; E.B -> 2 }
    return move { d } } }
object O { fun mk(own s: String): () -> String = move { s + "o" } }
class G<T>(val v: T) { fun go(own t: T): () -> Int = move { val a = 6; a } }
interface M { fun go(): () -> Int
    fun word(own s: String): () -> String = move { s + "d" } }
class A(val k: Int) : M { override fun go(): () -> Int { val d = this.k
    return move { d } } }
class D(val m: A) : M by m
fun <T : M> run(t: T): Int { val f = t.go()
    return f() }
fun ap(f: () -> Int): Int = f() + f()
fun main(): Unit {
    val c = C(3)
    val f = c.go()
    println("${f()}${f()}${c.again()}${c.plain()(4)}${C.mk(2)(4)}")
    println("${V(4).go()()}${E.B.go()()}${O.mk("z")()}${G("s").go("t")()}")
    println("${run(A(5))}${D(A(7)).go()()}${A(1).word("w")()}${ap(c.go())}")
}
"#,
        b"33658\n42zo6\n57wd6\n",
    );
}

/// 返回的闭包拥有自己的捕获，不依赖接收者：临时接收者在方法返回后即析构。
#[test]
fn a_method_closure_outlives_its_receiver() {
    assert_runs(
        r#"class C(val k: Int) { deinit() { println("~C${this.k}") }
    fun go(own p: P): () -> Int = move { println("run"); p.n } }
fun pick(b: Boolean): Unit { val c = C(5)
    var h = if (b) c.go(P(1)) else c.go(P(2))
    println("${h()}")
    h = c.go(P(3))
    println("${h()}") }
fun main(): Unit {
    val f = C(1).go(P(4))
    println("mid")
    println("${f()}${f()}")
    println("${C(2).go(P(6))()}")
    pick(true)
    pick(false)
}
"#,
        b"~C1\nmid\nrun\nrun\n44\n~C2\nrun\n~6\n6\nrun\n1\n~1\nrun\n3\n~3\n~C5\nrun\n2\n~2\nrun\n3\n~3\n~C5\n~4\n",
    );
}

/// 插值就地借用捕获对象的 `String` 字段，不移出环境，闭包可重复调用。
#[test]
fn an_interpolation_reads_a_captured_string_field() {
    assert_runs(
        r#"class I(val t: String)
value class W(val s: String, val n: Int)
class C(val name: String, val i: I, val w: W) { deinit() { println("~${this.name}") } }
fun mk(own x: C): () -> Unit = move { println("${x.name}-${x.i.t}-${x.w.s}-${x.w.n}") }
fun value(own w: W): () -> String = move { "${w.s}${w.n}" }
fun ap(f: () -> Unit): Unit = f()
fun lent(own c: C, d: C): Unit { ap({ println("n=${c.name}${d.name}") })
    println(c.name) }
fun maybe(own x: C?): () -> Unit = move { if (x != null) println("m=${x.name}") else println("nil") }
fun main(): Unit {
    val f = mk(C("a", I("i"), W("w", 1)))
    f()
    f()
    println(value(W("v", 2))())
    lent(C("b", I("i"), W("w", 1)), C("c", I("i"), W("w", 1)))
    maybe(C("d", I("i"), W("w", 1)))()
    maybe(null)()
    println("end")
}
"#,
        b"a-i-w-1\na-i-w-1\nv2\nn=bc\nb\n~b\n~c\nm=d\n~d\nnil\nend\n~a\n",
    );
}

/// 转交另一个工厂的结果：布局沿调用链传递，环境只由最终持有者析构一次，与声明次序无关。
#[test]
fn a_factory_forwards_another_factorys_closure() {
    assert_runs(
        r#"fun main(): Unit {
    val a = twice(3)
    println("${a()}${a()}")
    println("${via(4)()}")
    val b = later(true)
    val c = later(false)
    println("${b()}${c()}")
    for (i in 0..<3) { val f = via(i)
        if (i == 1) continue
        println("i${f()}") }
    println("${pointer()(1)}")
    println("end")
}
fun twice(n: Int): () -> Int = (via(n))
fun via(n: Int): () -> Int = mk(P(n))
fun later(b: Boolean): () -> Int { println("later")
    return via(if (b) 7 else 8) }
fun mk(own p: P): () -> Int = move { p.n + 1 }
fun inc(n: Int): Int = n + 1
fun raw(): (Int) -> Int = ::inc
fun pointer(): (Int) -> Int = raw()
"#,
        b"44\n~4\n5\nlater\nlater\n89\ni1\n~0\n~1\ni3\n~2\n2\nend\n~8\n~7\n~3\n",
    );
}

/// `move` 闭包把另一个闭包整体移入环境：每次调用只借出，外层析构时内层环境各析构一次。
#[test]
fn a_move_closure_owns_another_closure() {
    assert_runs(
        r#"fun main(): Unit {
    val a = P(1)
    val b = P(2)
    val f = move { a.n + 1 }
    val g = move { f() + b.n }
    val h = move { g() * 10 }
    println("${h()}${h()}")
    println("${early(true)}${early(false)}")
    val w = wrap(P(5))
    println("${w(3)}${w(4)}")
    for (i in 0..<3) { val x = P(i)
        val y = move { x.n + 1 }
        val z = move { y() + 1 }
        if (i == 1) continue
        println("${z()}") }
    val two: (String, P) -> String = move { s, p -> s + "${p.n}" }
    val t: (Int) -> String = move { n -> if (n > 0) two("a", P(n)) + "z" else "none" }
    println(t(1))
    println(t(0))
    val p = ::inc
    val q = move { p(1) }
    println("${q()}")
    println("${gen("s")}${gen(3)}")
    println("end")
}
fun early(c: Boolean): Int { val k = P(4)
    val f = move { k.n + 1 }
    if (c) return 0
    val g = move { f() + 1 }
    if (g() > 100) return 1
    return g() }
fun wrap(own p: P): (Int) -> Int { val f = mk(p)
    return move { n -> f(n) + 1 } }
fun mk(own p: P): (Int) -> Int = move { x -> p.n + x }
fun inc(n: Int): Int = n + 1
fun <T : Display> gen(own t: T): Int { val f = move { println("${t}")
        2 }
    val g = move { f() + 1 }
    return g() + g() }
"#,
        b"4040\n~4\n~4\n06\n910\n2\n~0\n~1\n4\n~2\n~1\na1z\nnone\n2\ns\ns\n3\n3\n66\nend\n~5\n~2\n~1\n",
    );
}

/// 实参里的 `?` 提前离开时，已借出的内层闭包先归还，环境仍只析构一次。
#[test]
fn an_abandoned_inner_call_keeps_the_captured_closure() {
    assert_runs(
        r#"fun big(n: Int): Result<Int, String> = if (n > 1) Ok(n) else Err("small")
fun mk(own p: P): (Int) -> Int = move { x -> p.n + x }
fun wrap(n: Int): () -> Result<Int, String> { val f = mk(P(n))
    return move { val v = f(big(n)?)
        println("v${v}")
        Ok(v) } }
fun main(): Unit {
    val a = wrap(1)
    println("${a() is Ok}${a() is Ok}")
    println("${wrap(2)() is Ok}")
    println("end")
}
"#,
        b"falsefalse\nv4\n~2\ntrue\nend\n~1\n",
    );
}

/// 函数值调用的 MoveOnly 结果直接取字段：只调用一次，读出字段后析构父对象。
#[test]
fn a_callback_result_lends_its_field() {
    assert_runs(
        r#"class Q(val p: P, val k: String) { deinit() { println("~" + this.k) } }
fun big(n: Int): Result<Int, String> = if (n > 1) Ok(n) else Err("small")
fun ap(f: (Int) -> P, k: Int): Int = f(k).n
fun deep(f: (Int) -> Q): Unit { println("${f(1).p.n}")
    println(f(2).k) }
fun until(f: (Int) -> P): Unit { for (i in 0..<3) { if (f(i).n == 1) break
        println("i${i}") } }
fun argument(f: (Int) -> P): Result<Int, String> = Ok(f(big(1)?).n)
fun after(f: (Int) -> P): Result<Int, String> = Ok(big(f(1).n)?)
fun maybe(f: (Int) -> P?, k: Int): Int { val n = f(k)?.n
    if (n == null) return 0
    return n }
fun main(): Unit {
    val mk: (Int) -> P = { x -> println("mk${x}")
        P(x) }
    println("${mk(9).n}")
    println("${ap({ x -> P(x) }, 2)}")
    deep({ x -> Q(P(x), "q${x}") })
    until({ x -> P(x) })
    println("${argument({ x -> P(x) }) is Ok}")
    println("${after({ x -> P(x) }) is Ok}")
    println("${maybe({ x -> if (x > 0) P(x) else null }, 0)}")
    println("${maybe({ x -> if (x > 0) P(x) else null }, 6)}")
}
"#,
        b"mk9\n~9\n9\n~2\n2\n~q1\n~1\n1\nq2\n~q2\n~2\n~0\ni0\n~1\nfalse\n~1\nfalse\n0\n~6\n6\n",
    );
}

/// 可变绑定的函数值没有唯一布局，移入另一个闭包仍在编译期拒绝。
#[test]
fn a_rebindable_closure_is_not_captured() {
    let outputs = super::element_place_internal_errors::run_single_and_project(
        "run",
        &format!(
            "{P}{}",
            r#"fun mk(own p: P): () -> Int = move { p.n }
fun main(): Unit { var f = mk(P(1))
    f = mk(P(2))
    val g = move { f() + 1 }
    println("${g()}") }
"#
        ),
    );
    for (output, code) in outputs.iter().zip([2, 1]) {
        assert_eq!(output.status.code(), Some(code));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("UnsupportedNode"), "{stderr}");
    }
}

/// ADR-0034 延后的形状仍在编译期拒绝，不进入代码生成。
#[test]
fn closures_with_two_layouts_stay_outside() {
    let outputs = super::element_place_internal_errors::run_single_and_project(
        "run",
        r#"class C(val k: Int) { fun go(b: Boolean): () -> Int { val d = this.k
    if (b) return move { d }
    return move { d + 1 } } }
fun main(): Unit { println("${C(3).go(true)()}") }
"#,
    );
    // 构建失败时单文件入口以 2 退出，项目入口以 1 退出。
    for (output, code) in outputs.iter().zip([2, 1]) {
        assert_eq!(output.status.code(), Some(code));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("UnsupportedNode"), "{stderr}");
    }
}
