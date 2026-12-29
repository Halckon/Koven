//! SPEC-1525（Guide 06/09/11）：普通 class 的可空堆字段，以及具名独占值借给可空形参。
//! 字段不收窄；非空读取走 `?.` 或 `borrow val` 后判空。每个所有者恰好析构一次。
use super::{TestDirectory, assert_both_native_entries};
use std::{fs, process::Command};

/// 七种堆字段：以 null 与非空建值、判空、`when`、整体赋值；字段逆声明序、元素逆序析构。
#[test]
fn nullable_heap_fields_build_test_assign_and_drop_in_order() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
class H(var l: List<R>?, var m: MutableList<Int>?, var a: Array<R>?, var q: Map<String, R>?,
        var w: MutableMap<String, Int>?, var b: Box<V>?, var c: Rc<R>?, val t: Int) {
    deinit() { println("H${this.t}") }
    fun empty(): Boolean = this.l == null && m == null && this.q == null
}
value class V(val r: R)
fun full(): H = H(listOf(R(1), R(2)), mutableListOf(7), arrayOf(R(3), R(4)), mapOf("a" to R(5)),
    mutableMapOf("b" to 1), Box(V(R(6))), Rc(R(8)), 1)
fun shape(h: H): String = when (h.b) { null -> "none"; else -> "box" }
fun main(): Unit {
    val e = H(null, null, null, null, null, null, null, 0)
    println("${e.empty()} ${shape(e)} ${e.a == null} ${e.w == null} ${e.c == null}")
    val h = full()
    println("${h.empty()} ${shape(h)} ${h.a != null} ${h.w != null} ${h.c != null}")
    h.l = listOf(R(9)); h.b = null; h.c = Rc(R(10)); h.q = null
    println("${shape(h)} ${h.q == null}")
    e.a = arrayOf(R(11)); e.w = mutableMapOf("c" to 2)
    val moved = h
    println("end ${moved.t}")
}
"#,
        b"true none true true true\nfalse box true true true\n~2\n~1\n~6\n~8\n~5\nnone true\n\
          end 1\nH1\n~10\n~4\n~3\n~9\nH0\n~11\n",
    );
}

/// 只读使用：`?.size`、`borrow val` 判空后读取与遍历、传给 `T?` 借用形参；`replace` 交回旧值。
#[test]
fn nullable_heap_fields_are_read_through_loans() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
value class S(val a: String, val b: Int)
class H(var l: List<R>?, val q: Map<String, Int>?, val b: Box<S>?, var c: Rc<R>?) {
    fun size(): Int = this.l?.size ?: -1
}
fun count(xs: List<R>?): Int { if (xs == null) { return 0 }; return xs.size }
fun show(s: S): Unit { println("${s.a}${s.b}") }
fun read(h: H): Int {
    borrow val l = h.l
    var sum = 0
    if (l != null) { for (r in l) { sum = sum + r.n }; sum = sum + l[0].n * 100 }
    borrow val q = h.q
    if (q != null) { for ((k, v) in q) { println("${k}${v}") } }
    borrow val b = h.b
    if (b != null) { show(b.value); sum = sum + b.value.b * 1000 }
    borrow val c = h.c
    if (c != null) { sum = sum + c.value.n * 10000 }
    return sum
}
fun main(): Unit {
    val h = H(listOf(R(1), R(2)), mapOf("k" to 5), Box(S("s", 3)), Rc(R(4)))
    println("${h.size()} ${h.q?.size ?: -1} ${count(h.l)} ${read(h)}")
    val old = replace(&h.l, null)
    val rc = replace(&h.c, Rc(R(6)))
    println("${h.size()} ${count(h.l)} ${count(old)} ${rc == null} ${read(h)}")
    println("end")
}
"#,
        b"k5\ns3\n2 1 2 43103\nk5\ns3\n-1 0 2 false 63000\nend\n~4\n~2\n~1\n~6\n",
    );
}

/// 判空借用的循环体中途 `return` 或 `?`：先归还循环借用，再归还判空视图，局部恰好析构一次。
#[test]
fn leaving_a_loop_over_a_narrowed_field_loan_ends_loans_in_order() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
class H(val l: List<R>?, val q: Map<String, R>?)
fun first(h: H, k: Int): Int {
    val own = R(90 + k)
    borrow val l = h.l
    if (l != null) { for (r in l) { if (r.n > k) { return r.n } } }
    return -1
}
fun keyed(h: H): Int {
    borrow val q = h.q
    if (q == null) { return 0 }
    for ((k, r) in q) { if (r.n > 2) { return r.n } }
    return -1
}
fun pairs(x: H, y: H): Int {
    borrow val a = x.l
    borrow val b = y.l
    if (a == null || b == null) { return 0 }
    for (r in a) { for (s in b) { for (z in a) { if (r.n + s.n > 4) { return r.n * 100 + s.n * 10 + z.n } } } }
    return -1
}
fun check(n: Int): Result<Int, String> = if (n > 1) Err("e") else Ok(n)
fun all(h: H): Result<Int, String> {
    borrow val l = h.l
    if (l != null) { for (r in l) { println("c${check(r.n)?}") } }
    return Ok(0)
}
fun main(): Unit {
    val h = H(listOf(R(1), R(2)), mapOf("a" to R(3)))
    println("${first(h, 1)} ${first(h, 5)} ${first(H(null, null), 0)} ${keyed(h)}")
    println("${pairs(h, H(listOf(R(4)), null))}")
    when (all(h)) { is Ok -> println("ok"); is Err -> println("err") }
    println("end")
}
"#,
        b"~91\n~95\n~90\n2 -1 -1 3\n~4\n141\nc1\nerr\nend\n~3\n~2\n~1\n",
    );
}

/// 具名独占值借给带存在位的可空形参：调用方保有所有权，可多次借出，来源可以是局部、形参、
/// 字段、元素与循环绑定。
#[test]
fn named_owners_are_lent_to_tagged_nullable_parameters() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
value class S(val a: String, val r: R)
enum class E { L(r: R), Z }
class H(val s: S, val t: Int)
fun f(s: S?): Unit { if (s == null) { println("null") } else { println("${s.a}${s.r.n}") } }
fun g(e: E?): Int { if (e == null) { return 0 }; return 1 }
fun m(q: Map<String, Int>?): Int { if (q == null) { return -1 }; return q.size }
fun lend(borrow s: S): Unit { f(s); f(s) }
fun rec(s: S?, k: Int): Int { if (s == null) { return k }; if (k == 0) { return s.r.n }; return rec(s, k - 1) }
fun main(): Unit {
    val s = S("a", R(1))
    f(s); lend(s); f(null)
    println("${rec(s, 2)}")
    val h = H(S("h", R(2)), 0)
    f(h.s)
    val xs = listOf(S("x", R(3)), S("y", R(4)))
    f(xs[1])
    for (x in xs) { f(x) }
    val e = E.L(R(5))
    println("${g(e)} ${g(null)}")
    val q = mapOf("k" to 1)
    println("${m(q)} ${m(null)} ${q.size}")
    println("end")
}
"#,
        b"a1\na1\na1\nnull\n1\nh2\ny4\nx3\ny4\n1 0\n1 -1 1\nend\n~5\n~4\n~3\n~2\n~1\n",
    );
}

/// `Box<T>?`、`Rc<T>?` 的调用结果作 Elvis 左侧：早退、循环控制与自有后备都只留一个所有者。
#[test]
fn boxed_call_results_join_through_elvis() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
value class V(val r: R)
fun code(v: V): Int = v.r.n
fun mk(k: Int): Box<V>? = if (k == 0) null else Box(V(R(k)))
fun rc(k: Int): Rc<R>? = if (k == 0) null else Rc(R(k))
fun early(k: Int): Int { val b = mk(k) ?: return -1; return code(b.value) }
fun main(): Unit {
    println("${early(0)} ${early(1)}")
    for (k in 0..<3) { val c = rc(k) ?: continue; println("c${c.value.n}") }
    val d = mk(0) ?: Box(V(R(7)))
    println("d${code(d.value)}")
}
"#,
        b"~1\n-1 1\nc1\n~1\nc2\n~2\nd7\n~7\n",
    );
}

/// Guide 06/10：字段不收窄，独占字段不能经 `!!` 或 `?:` 移出所有者。
#[test]
fn nullable_heap_fields_neither_narrow_nor_move_out() {
    for (body, code) in [
        ("if (h.o != null) { println(\"${h.o.size}\") }", "L0165"),
        ("val x = h.o!!", "L0132"),
        ("val x = h.o ?: listOf(1)", "L0132"),
    ] {
        let directory = TestDirectory::create();
        let source = directory.0.join("main.ko");
        fs::write(
            &source,
            format!("class H(val o: List<Int>?, val t: Int)\nfun main(): Unit {{ val h = H(null, 1); {body} }}\n"),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("check")
            .arg(&source)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(code),
            "{body}: {stderr}"
        );
    }
}
