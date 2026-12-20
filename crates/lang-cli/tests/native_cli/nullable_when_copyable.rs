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
