//! SPEC-1310：可空 `IntRange?` / `LongRange?` 局部变量与形参 Elvis 汇合。
use super::assert_both_native_entries;

#[test]
fn nullable_range_elvis_local_and_parameter() {
    assert_both_native_entries(
        r#"
fun pickInt(r: IntRange?, fallback: IntRange): IntRange = r ?: fallback

fun pickLong(r: LongRange?, fallback: LongRange): LongRange = r ?: fallback

fun pickIntBlock(r: IntRange?, fallback: IntRange): IntRange {
    return r ?: fallback
}

fun main(): Unit {
    val ri: IntRange? = null
    val di = 1..5
    val vi = ri ?: di

    val rl: LongRange? = null
    val dl = 100L..200L
    val vl = rl ?: dl

    val a = pickInt(null, 1..5)
    val b = pickInt(10..20, 1..5)
    val c = pickLong(null, 100L..200L)
    val d = pickLong(300L..400L, 100L..200L)
    val e = pickIntBlock(null, 7..9)

    println("${3 in vi} ${150L in vl}")
    println("${3 in a} ${15 in b} ${150L in c} ${350L in d} ${8 in e}")
}
"#,
        b"true true\ntrue true true true true\n",
    );
}

#[test]
fn nullable_range_elvis_literal_rhs() {
    assert_both_native_entries(
        r#"
fun pickIntLit(r: IntRange?): IntRange = r ?: (1..5)

fun pickIntExcl(r: IntRange?): IntRange = r ?: (1..<5)

fun pickIntExpr(r: IntRange?, a: Int, b: Int): IntRange = r ?: (a..b + 1)

fun pickLongLit(r: LongRange?): LongRange = r ?: (10L..20L)

fun main(): Unit {
    val ri: IntRange? = null
    val vi = ri ?: (1..5)
    val rl: LongRange? = null
    val vl = rl ?: (10L..20L)

    val a = pickIntLit(null)
    val b = pickIntLit(10..12)
    val c = pickIntExcl(null)
    val d = pickIntExpr(null, 2, 4)
    val e = pickLongLit(null)

    println("${3 in vi} ${5 in vi} ${15L in vl}")
    println("${1 in a} ${11 in b} ${4 in c} ${5 in c} ${5 in d} ${15L in e}")
}
"#,
        b"true true true\ntrue true true false true true\n",
    );
}
