//! SPEC-1372：可空回退里只影响所在分支的调用，以及 `Unit?` 的回退。
use super::{assert_both_native_entries, assert_build_unsupported};

/// 回退调用只在缺值时执行；转借的借用形参在调用后仍由调用方持有。
#[test]
fn lazy_scalar_fallbacks_relend_borrowed_parameters() {
    assert_both_native_entries(
        r#"class K(val n: Int) { deinit() { println("drop ${this.n}") } }
fun same(s: String): Boolean {
    println("same ${s}")
    return s == "a"
}
fun total(k: K): Int = k.n
fun mix(k: K, s: String, n: Int): Int = if (s == "m") k.n + n else 0
fun sum(xs: List<Int>): Int {
    var t = 0
    for (x in xs) { t = t + x }
    return t
}
fun flag(x: Boolean?, s: String): Boolean = x ?: (same(s) && s != "b")
fun number(x: Int?, k: K): Int = x ?: total(k)
fun combined(x: Int?, k: K): Int {
    val r = x ?: mix(k, "m", 3) + 1
    return r + k.n
}
fun list(x: Int?, xs: List<Int>): Int = x ?: sum(xs)
fun main() {
    println("${flag(null, "a")}${flag(null, "b")}${flag(false, "a")}")
    val k = K(5)
    println("${number(null, k)}${number(6, k)}")
    println("${combined(null, k)}")
    println("${list(null, listOf(1, 2, 3))}${list(9, listOf(1))}")
}
"#,
        b"same a\nsame b\ntruefalsefalse\n56\n14\n69\ndrop 5\n",
    );
}

/// `Unit?` 的左侧与回退各自最多求值一次，存在时跳过回退。
#[test]
fn nullable_unit_falls_back_in_statement_and_value_positions() {
    assert_both_native_entries(
        r#"class K(val n: Int) {
    fun show(): Unit { println("K${n}") }
}
fun fallback(): Unit { println("fallback") }
fun say(s: String, n: Int): Unit { println("${s}${n}") }
fun done(): Unit {}
fun find(x: Int): Unit? {
    println("find ${x}")
    if (x > 0) { return done() }
    return null
}
fun tail(u: Unit?): Unit { u ?: fallback() }
fun body(u: Unit?): Unit = u ?: println("body")
fun show(k: K?, text: String): Unit { k?.show() ?: println("no ${text}") }
fun main() {
    tail(null)
    tail(done())
    body(null)
    find(0) ?: say("a", 1)
    find(1) ?: say("b", 2)
    val z: Unit = find(0) ?: fallback()
    show(K(7), "x")
    show(null, "y")
}
"#,
        b"fallback\nbody\nfind 0\na1\nfind 1\nfind 0\nfallback\nK7\nno y\n",
    );
}

/// 回退会消费外部所有者时，两条边的清理不对称，保留结构化拒绝。
#[test]
fn owner_consuming_unit_fallback_stays_unsupported() {
    assert_build_unsupported(
        r#"class K(val n: Int)
fun take(own k: K): Unit { println("${k.n}") }
fun f(u: Unit?): Unit {
    val k = K(1)
    u ?: take(k)
}
fun main() { f(null) }
"#,
    );
}
