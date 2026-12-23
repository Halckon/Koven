//! SPEC-1296：可空 `IntRange?` / `LongRange?` 局部变量与形参 Elvis 汇合。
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
