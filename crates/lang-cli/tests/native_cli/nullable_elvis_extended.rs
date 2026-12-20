use super::*;

#[test]
fn copyable_non_scalar_local_and_param_elvis_runs_on_both_entries() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)
enum class Code { Empty, Value(v: Int) }

fun makePoint(x: Int, y: Int): Point {
    println("fallback-point")
    return Point(x, y)
}

fun makeCode(v: Int): Code {
    println("fallback-code")
    return Code.Value(v)
}

fun pickPointExpr(p: Point?, fallback: Point): Point = p ?: fallback

fun pickPointBlock(p: Point?): Point {
    return p ?: Point(9, 10)
}

fun pickCode(c: Code?): Code = c ?: Code.Empty

fun pickDouble(x: Double?): Double = x ?: -1.5

fun pickFloat(x: Float?): Float {
    val local: Float? = x
    return local ?: -0.5f
}

fun main(): Unit {
    val someP: Point? = Point(3, 4)
    val noP: Point? = null
    val p1 = someP ?: makePoint(0, 0)
    val p2 = noP ?: makePoint(7, 8)
    val p3 = pickPointExpr(Point(1, 2), Point(0, 0))
    val p4 = pickPointExpr(null, Point(5, 6))
    val p5 = pickPointBlock(null)

    val someC: Code? = Code.Value(42)
    val noC: Code? = null
    val c1 = someC ?: makeCode(0)
    val c2 = noC ?: makeCode(99)
    val c3 = pickCode(null)

    val xs = listOf(0.0, 2.5)
    val d1 = xs.getOrNull(0) ?: -9.5
    val d2 = xs.getOrNull(5) ?: -9.5
    val d3 = pickDouble(null)
    val f1 = pickFloat(null)
    val f2 = pickFloat(1.25f)

    var c2v = -1
    when (c2) {
        is Code.Value -> c2v = c2.v
        is Code.Empty -> c2v = 0
    }
    var c3empty = false
    when (c3) {
        is Code.Empty -> c3empty = true
        is Code.Value -> c3empty = false
    }
    if (p1.x != 3 || p1.y != 4) { error("p1") }
    if (p2.x != 7 || p2.y != 8) { error("p2") }
    if (p3.x != 1 || p4.x != 5 || p5.x != 9) { error("params") }
    if (c1 != Code.Value(42) || c2v != 99 || !c3empty) { error("codes") }
    if (d1 != 0.0 || d2 != -9.5 || d3 != -1.5) { error("doubles") }
    if (f1 != -0.5f || f2 != 1.25f) { error("floats") }
    println("ok")
}
"#,
        b"fallback-point
fallback-code
ok
",
    );
}
