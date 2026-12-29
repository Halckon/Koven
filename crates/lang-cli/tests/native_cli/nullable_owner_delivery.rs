//! SPEC-1561：前端已接受的自有 `V?` 写法都能生成原生程序，每个载荷在每条路径上只析构一次。
use super::assert_both_native_entries;

const P: &str = "class P(val n: Int) { deinit() { println(\"~${this.n}\") } }\n";

/// `when` 的主体直接是临时的 `V?`：分支里没有名字可用，只读存在位；载荷在整个 `when`
/// 结束时析构，`return` 离开时在离开前析构。
#[test]
fn a_temporary_subject_is_tested_and_dropped_once() {
    for (declaration, ty, value) in [
        (
            "value class V(val p: P, val s: String)\n",
            "V",
            "V(P(@), \"s@\")",
        ),
        ("", "Map<Int, P>", "mapOf(1 to P(@))"),
        ("", "List<P>", "listOf(P(@))"),
        ("", "MutableList<P>", "mutableListOf(P(@))"),
        ("", "Array<P>", "arrayOf(P(@))"),
    ] {
        let source = r#"fun g(k: Int): $T? = if (k == 0) null else $3
fun name(k: Int): String { return when (g(k)) { null -> "a${k}"; else -> "b${k}" } }
fun leave(k: Int): Int { for (i in 0..<2) { when (g(k)) { null -> return 7; else -> { if (i == 1) { return 8 }
        println("c") } } }
    return 9 }
fun main(): Unit { when (g(1)) { null -> println("null"); else -> println("v") }
    when (g(0)) { null -> println("null"); else -> println("v") }
    println(name(0) + name(1))
    println("${leave(0)}")
    println("${leave(1)}")
    var m = mutableMapOf<Int, $T>()
    m[1] = $4
    m[2] = $5
    when (m.remove(1)) { null -> println("null"); else -> println("v") }
    val n = when (m.remove(1)) { null -> 0; else -> 1 }
    println("${n}${m.size}") }
"#
        .replace("$T", ty)
        .replace("$3", &value.replace('@', "3"))
        .replace("$4", &value.replace('@', "4"))
        .replace("$5", &value.replace('@', "5"));
        assert_both_native_entries(
            &format!("{P}{declaration}{source}"),
            b"v\n~3\nnull\n~3\na0b1\n7\nc\n~3\n~3\n8\nv\n~4\n01\n~5\n",
        );
    }
}

/// `String` 主体与上面相同，另覆盖 Copyable 枚举作 `remove` 的值。
#[test]
fn removed_text_and_copyable_enums_are_tested() {
    assert_both_native_entries(
        r#"enum class E { A, B(n: Int) }
fun main(): Unit { var t = mutableMapOf<Int, String>()
    t[1] = "t${1}"
    when (t.remove(1)) { null -> println("null"); else -> println("v") }
    when (t.remove(1)) { null -> println("null"); else -> println("v") }
    var m = mutableMapOf<Int, E>()
    m[1] = E.B(3)
    m[2] = E.A
    val r = m.remove(1)
    println("${r == null}")
    when (r) { null -> println("null"); is E.B -> println("B${r.n}"); is E.A -> println("A") }
    val e = m.remove(2) ?: E.B(1)
    when (e) { is E.A -> println("A"); else -> println("o") }
    println("${m.remove(5) == null}${m.size}") }
"#,
        b"v\nnull\nfalse\nB3\nA\ntrue0\n",
    );
}

/// 可空字段存放泛型实例，与对应的非空字段使用同一套布局。
#[test]
fn generic_payloads_are_stored_in_nullable_fields() {
    let source = r#"value class G<T>(val p: P, val v: T)
class C<T>(val v: T, val p: P)
enum class O<T> { N, S(v: T, p: P) }
class H(val g: G<Int>?, val c: C<Int>?, val o: O<Int>?)
class K<T>(val t: T, val g: G<String>?, val c: C<T>?, val p: P?)
fun see(h: H): Unit { when (h.g) { null -> println("null"); else -> println("g") }
    if (h.c == null) { println("null") } else { println("c") }
    when (h.o) { null -> println("null"); else -> println("o") } }
fun main(): Unit { see(H(null, null, null))
    see(H(G(P(1), 4), C(5, P(2)), O.S(6, P(3))))
    val k = K<Int>(1, G<String>(P(4), "x${1}"), C<Int>(7, P(5)), null)
    if (k.g != null) { println("k") }
    if (k.p == null) { println("null") }
    println("end") }
"#;
    assert_both_native_entries(
        &format!("{P}{source}"),
        b"null\nnull\nnull\ng\nc\no\n~3\n~2\n~1\nk\nnull\nend\n~5\n~4\n",
    );
}

/// 值位 `if`／`when` 的分支尾值移走已收窄的 owner；另一条边只释放空包装。
#[test]
fn a_branch_tail_moves_the_narrowed_owner() {
    let source = r#"value class V(val p: P)
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun np(k: Int): P? = if (k == 0) null else P(k)
fun eat(own p: P): Unit { println("eat${p.n}") }
fun see(p: P): Unit { println("see${p.n}") }
fun given(own x: P?): Unit { val r = if (x != null) x else P(8)
    println("given${r.n}") }
fun text(k: Int): Unit { val x = nm(k)
    val r = if (x != null) x else "none"
    println(r)
    val y = nm(k)
    val s = when (y) { null -> "none"; else -> y }
    println(s)
    val z = nm(k)
    println("<" + (if (z == null) "none" else z) + ">")
    val o = nm(k)
    val q: String? = if (o != null) o else null
    println(q ?: "null") }
fun list(k: Int): Unit { val x = if (k == 0) null else listOf(k)
    val r = when (x) { null -> listOf(9, 9); else -> { println("got"); x } }
    println("${r.size}") }
fun inline(k: Int): Unit { val x = if (k == 0) null else V(P(k))
    val r = if (x != null) x else V(P(6))
    println("${r.p.n}") }
fun main(): Unit { for (k in 0..<2) { val x = np(k)
        val r = if (x != null) x else P(9)
        println("${r.n}") }
    for (k in 0..<2) { val x = np(k)
        eat(if (x != null) x else P(9))
        val y = np(k)
        see(if (y != null) y else P(8)) }
    given(np(0))
    given(np(1))
    for (k in 0..<2) { text(k)
        list(k)
        inline(k) }
    var m = mutableMapOf<Int, P>()
    m[1] = P(5)
    val x = m.remove(1)
    val r = if (x == null) P(4) else x
    println("${r.n}") }
"#;
    assert_both_native_entries(
        &format!("{P}{source}"),
        concat!(
            "9\n~9\n1\n~1\neat9\n~9\nsee8\n~8\neat1\n~1\nsee1\n~1\n",
            "given8\n~8\ngiven1\n~1\n",
            "none\nnone\n<none>\nnull\n2\n6\n~6\n",
            "n1\nn1\n<n1>\nn1\ngot\n1\n1\n~1\n5\n~5\n",
        )
        .as_bytes(),
    );
}

/// Elvis 右侧移走外层局部：左侧是临时值时与具名左侧相同，未选中的边释放该局部。
#[test]
fn an_elvis_fallback_moves_an_owned_local() {
    assert_both_native_entries(
        r#"class Q(val n: Int)
class S(val s: String) { fun up(): String = this.s + "^" }
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun nq(k: Int): Q? = if (k == 0) null else Q(k)
fun ms(k: Int): S? = if (k == 0) null else S("s${k}")
fun pick(k: Int, own a: String, own b: String): String = nm(k) ?: if (k == 0) a else b
fun back(k: Int): String { val d = "d${k}"
    if (k == 0) { return nm(k) ?: d }
    return d }
fun f(k: Int): Unit { val a = "a${k}"
    val r = nm(k) ?: a
    println(r)
    val b = "b${k}"
    println(nm(k) ?: b)
    val c = "c${k}"
    println((ms(k)?.up() ?: c) + "!")
    val e = "e${k}"
    println(nm(k) ?: nm(k) ?: e)
    val q = Q(5)
    println("${(nq(k) ?: q).n}")
    val y = nm(7)
    if (y != null) { println(nm(k) ?: y) }
    var m = mutableMapOf<Int, List<Int>>()
    m[1] = listOf(1)
    val l = listOf(2, 2)
    println("${(m.remove(k) ?: l).size}")
    println(pick(k, "x", "y") + back(k)) }
fun main(): Unit { for (k in 0..<2) { f(k) } }
"#,
        b"a0\nb0\nc0!\ne0\n5\nn7\n2\nxd0\nn1\nn1\ns1^!\nn1\n1\nn1\n1\nn1d1\n",
    );
}

/// 自有 Elvis 位于 `return`、初始化、赋值、实参与插值里 `if`／`when` 的分支中。
#[test]
fn an_owned_elvis_is_delivered_from_a_branch() {
    let source = r#"fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun np(k: Int): P? = if (k == 0) null else P(k)
fun f(k: Int): String { return when (k) { 0 -> nm(0) ?: "x"; 1 -> { val q = nm(1) ?: "z"
        println("in")
        q }; else -> "a" } }
fun g(k: Int): String { return if (k == 0) nm(0) ?: "x" else nm(k) ?: "y" }
fun h(k: Int): Unit { val r = if (k == 0) (nm(k) ?: "x") else { println("blk")
        nm(k) ?: "y" }
    println(r)
    println(when (k) { 0 -> nm(k) ?: "w"; else -> "e" })
    var s = ""
    s = if (k == 0) nm(k) ?: "s0" else "s1"
    println("${s}${if (k == 0) nm(k) ?: "i0" else "i1"}") }
fun i(k: Int): P { return if (k < 2) np(k) ?: P(8) else when (k) { 2 -> P(7); else -> np(k) ?: P(6) } }
fun main(): Unit { println(f(0) + f(1) + f(2))
    println(g(0) + g(1))
    h(0)
    h(1)
    for (k in 0..<4) { val p = i(k)
        println("${p.n}") } }
"#;
    assert_both_native_entries(
        &format!("{P}{source}"),
        concat!(
            "in\nxn1a\nxn1\nx\nw\ns0i0\nblk\nn1\ne\ns1i1\n",
            "8\n~8\n1\n~1\n7\n~7\n3\n~3\n",
        )
        .as_bytes(),
    );
}

/// `own` 形参由函数持有，`?.` 与局部一样只借用它；借用的 MoveOnly 值类同样可读。
#[test]
fn own_parameters_are_read_through_safe_calls() {
    let source = r#"class S(val n: Int) { fun twice(): Int = this.n * 2 }
value class V(val p: P, val k: Int)
fun a(own x: P?): Int = x?.n ?: 0
fun b(own x: S?): Int { val z = x?.twice() ?: 0
    return z + (x?.n ?: 1) }
fun c(own x: V?): Int = x?.k ?: 0
fun d(own x: P): Int = x?.n ?: 0
fun e(x: V?): Int = x?.k ?: 0
fun main(): Unit { println("${a(P(3))}${a(null)}")
    println("${b(S(4))}${b(null)}")
    println("${c(V(P(5), 6))}${c(null)}")
    println("${d(P(7))}")
    println("${e(V(P(9), 6))}${e(null)}") }
"#;
    assert_both_native_entries(
        &format!("{P}{source}"),
        b"~3\n30\n121\n~5\n60\n~7\n7\n~9\n60\n",
    );
}

/// 借用的 `Box<T>?` 用 `when` 判空后读内容，形参与循环元素相同。
#[test]
fn a_borrowed_nullable_box_is_read_after_when() {
    assert_both_native_entries(
        r#"value class V(val n: Int)
enum class E { A, B(n: Int) }
fun f(b: Box<V>?): Int { return when (b) { null -> 1; else -> b.value.n } }
fun h(b: Box<E>?): Int { return when (b) { null -> 1; else -> when (b.value) { is E.A -> 2; is E.B -> 3 } } }
fun see(b: Box<V>): Int = b.value.n + 10
fun j(b: Box<V>?): Int = when (b) { null -> 1; else -> see(b) }
fun main(): Unit { val x: Box<V>? = Box(V(5))
    println("${f(Box(V(2)))}${f(null)}${f(x)}")
    println("${j(x)}${j(null)}")
    println("${h(Box(E.B(1)))}${h(Box(E.A))}${h(null)}")
    val l = listOf<Box<V>?>(null, Box(V(8)))
    for (q in l) { when (q) { null -> println("n"); else -> println("${q.value.n}") } } }
"#,
        b"215\n151\n321\nn\n8\n",
    );
}

/// `mk().xs?.size` 只借用字段：读完长度后整个临时父对象析构一次，字段逆序。
#[test]
fn a_field_of_a_temporary_owner_is_measured() {
    let source = r#"class C(val o: List<P>?)
value class V(val o: List<P>?, val p: P)
class W(val c: C, val m: Map<Int, P>?)
fun mk(k: Int): C = C(if (k == 0) null else listOf(P(k), P(k + 1)))
fun mo(k: Int): C? = if (k == 0) null else mk(k)
fun mw(k: Int): W = W(mk(k), mapOf(1 to P(k + 5)))
fun main(): Unit { println("${mk(1).o?.size ?: 0}")
    println("${mk(0).o?.size ?: 0}")
    println("${V(listOf(P(1)), P(2)).o?.size ?: 0}")
    println("${mw(1).c.o?.size ?: 0}")
    println("${mw(3).m?.size ?: 0}")
    println("${(mo(0) ?: mk(6)).o?.size ?: 0}")
    println("${mo(7)!!.o?.size ?: 0}")
    if (mk(3).o?.size == 2) { println("two") }
    println("end") }
"#;
    assert_both_native_entries(
        &format!("{P}{source}"),
        concat!(
            "~2\n~1\n2\n0\n~2\n~1\n1\n~6\n~2\n~1\n2\n~8\n~4\n~3\n1\n",
            "~7\n~6\n2\n~8\n~7\n2\n~4\n~3\ntwo\nend\n",
        )
        .as_bytes(),
    );
}
