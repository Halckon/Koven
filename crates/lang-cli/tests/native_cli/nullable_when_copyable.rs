use super::*;

#[test]
fn copyable_char_value_class_and_enum_nullable_when_runs_on_both_entries() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)
enum class Code { Empty, Value(v: Int) }

fun sumPoint(p: Point): Int = p.x + p.y

fun classifyChar(c: Char?): Int = when (c) {
    null -> -1
    else -> if (c == 'k') { 10 } else { 20 }
}

fun classifyPoint(p: Point?): Int = when (p) {
    null -> -1
    else -> sumPoint(p)
}

fun classifyCode(c: Code?): Int = when (c) {
    null -> -1
    else -> when (c) {
        is Code.Empty -> 0
        is Code.Value -> c.v
    }
}

fun makePoint(flag: Boolean): Point? {
    println("make")
    return if (flag) { Point(3, 4) } else { null }
}

fun main(): Unit {
    if (classifyChar(null) != -1 || classifyChar('k') != 10 || classifyChar('z') != 20) {
        error("char")
    }
    if (classifyPoint(null) != -1 || classifyPoint(Point(4, 5)) != 9) {
        error("point")
    }
    if (classifyCode(null) != -1 || classifyCode(Code.Empty) != 0 || classifyCode(Code.Value(7)) != 7) {
        error("code")
    }
    val t1 = when (makePoint(true)) {
        null -> -1
        else -> 1
    }
    val t2 = when (makePoint(false)) {
        null -> -1
        else -> 1
    }
    var stmtOut = 0
    val localP: Point? = Point(8, 9)
    when (localP) {
        null -> stmtOut = -1
        else -> stmtOut = localP.x * 10 + localP.y
    }
    if (t1 != 1 || t2 != -1 || stmtOut != 89) {
        error("temp/stmt")
    }
    println("ok")
}
"#,
        b"make
make
ok
",
    );
}

#[test]
fn floating_and_nullable_floating_multi_arm_when_runs_on_both_entries() {
    let source = r#"
fun classifyDouble(x: Double?, target: Double): Int = when (x) {
    null -> -1
    0.0 -> 10
    1.5 -> 20
    target -> 30
    else -> if (x > 2.0) { 40 } else { 50 }
}

fun classifyFloat(x: Float?): Int = when (x) {
    -2.5f -> 1
    null -> 0
    0.5f -> 2
    else -> if (x > 0.0f) { 3 } else { 4 }
}

fun classifyNonNull(x: Double): Int = when (x) {
    0.0 -> 100;
    -1.5 -> 200
    else -> 300
}

fun sideEffect(v: Double): Double {
    println("eval")
    return v
}

fun main(): Unit {
    val nan: Double? = 0.0 / 0.0
    val negZero: Double? = -0.0
    val noneD: Double? = null
    val d1: Double? = 1.5
    val d2: Double? = 3.25
    val d3: Double? = 4.5
    println("${classifyDouble(noneD, 3.25)} ${classifyDouble(negZero, 3.25)} ${classifyDouble(d1, 3.25)} ${classifyDouble(d2, 3.25)} ${classifyDouble(d3, 3.25)} ${classifyDouble(nan, 0.0 / 0.0)}")

    val noneF: Float? = null
    val f1: Float? = -2.5f
    val f2: Float? = 0.5f
    val f3: Float? = 9.0f
    val f4: Float? = -9.0f
    println("${classifyFloat(noneF)} ${classifyFloat(f1)} ${classifyFloat(f2)} ${classifyFloat(f3)} ${classifyFloat(f4)}")

    println("${classifyNonNull(-0.0)} ${classifyNonNull(-1.5)} ${classifyNonNull(0.0 / 0.0)}")

    var stmt = 0
    when (noneD) {
        sideEffect(1.0) -> { stmt = 1 }
        null -> { stmt = 2 }
    }
    println("stmt=${stmt}")
}
"#;
    assert_both_native_streams(
        source,
        b"-1 10 20 30 40 50
0 1 2 3 4
100 200 300
eval
stmt=2
",
        b"",
    );
}

#[test]
fn copyable_value_class_and_enum_nullable_multi_arm_eq_when_runs_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class Score(val v: Int)
enum class Color { Red, Green, Blue }

fun scoreOf(s: Score?): Int = when (s) {
    null -> -1
    Score(1) -> 10
    Score(2), Score(3) -> 20
    else -> s.v
}

fun colorCode(c: Color?): Int = when (c) {
    null -> 0
    Color.Red, Color.Green -> 1
    Color.Blue -> 2
}

fun colorElse(c: Color?): Int = when (c) {
    Color.Red -> 9
    null -> 0
    else -> 4
}

fun main() {
    println("${scoreOf(null)},${scoreOf(Score(1))},${scoreOf(Score(2))},${scoreOf(Score(3))},${scoreOf(Score(7))}")
    println("${colorCode(null)},${colorCode(Color.Red)},${colorCode(Color.Green)},${colorCode(Color.Blue)}")
    println("${colorElse(null)},${colorElse(Color.Red)},${colorElse(Color.Blue)}")
}
"#,
        b"-1,10,20,20,7\n0,1,1,2\n0,9,4\n",
    );
}
