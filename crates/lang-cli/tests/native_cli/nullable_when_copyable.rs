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
fn nullable_integer_when_supports_in_and_not_in_ranges() {
    let source = r#"
fun bound(label: String, value: Int): Int {
    println(label)
    return value
}

fun classify(x: Int?): Int = when (x) {
    in 1..5 -> 10
    null -> -1
    in 6..<10 -> 20
    else -> 30
}

fun classifyNotIn(x: Int?): Int = when (x) {
    !in 1..5 -> 100
    else -> 200
}

fun main(): Unit {
    val none: Int? = null
    val a: Int? = 3
    val b: Int? = 5
    val c: Int? = 6
    val d: Int? = 10
    println("${classify(none)} ${classify(a)} ${classify(b)} ${classify(c)} ${classify(d)}")
    println("${classifyNotIn(none)} ${classifyNotIn(a)} ${classifyNotIn(d)}")

    var out = 0
    when (none) {
        in bound("lo", 1)..bound("hi", 5) -> { out = 1 }
        null -> { out = 2 }
    }
    println("out=${out}")
}
"#;
    assert_both_native_streams(
        source,
        b"-1 10 10 20 30
100 200 100
lo
hi
out=2
",
        b"",
    );
}

#[test]
fn nullable_copyable_enum_when_supports_case_values_and_type_tests() {
    let source = r#"
enum class Color { R, G, B }
enum class Opt { A, B(v: Int) }

fun colorCode(c: Color?): Int = when (c) {
    null -> -1
    Color.R -> 1
    Color.G -> 2
    Color.B -> 3
}

fun colorCodeNullLate(c: Color?): Int = when (c) {
    Color.R -> 10
    null -> -2
    Color.G -> 20
    Color.B -> 30
}

fun optValueMixed(o: Opt?): Int = when (o) {
    null -> -1
    Opt.A -> 0
    is Opt.B -> o.v
}

fun optValueTypeTests(o: Opt?): Int = when (o) {
    null -> -1
    is Opt.A -> 0
    is Opt.B -> o.v
}

fun optValueNegated(o: Opt?): Int = when (o) {
    !is Opt.B -> -1
    is Opt.B -> o.v
}

fun optValueWithElse(o: Opt?): Int = when (o) {
    is Opt.B -> o.v
    else -> -9
}

fun main(): Unit {
    println("${colorCode(null)} ${colorCode(Color.R)} ${colorCode(Color.G)} ${colorCode(Color.B)}")
    println("${colorCodeNullLate(null)} ${colorCodeNullLate(Color.R)} ${colorCodeNullLate(Color.G)} ${colorCodeNullLate(Color.B)}")
    println("${optValueMixed(null)} ${optValueMixed(Opt.A)} ${optValueMixed(Opt.B(7))}")
    println("${optValueTypeTests(null)} ${optValueTypeTests(Opt.A)} ${optValueTypeTests(Opt.B(9))}")
    println("${optValueWithElse(null)} ${optValueWithElse(Opt.A)} ${optValueWithElse(Opt.B(42))}")
    println("${optValueNegated(null)} ${optValueNegated(Opt.A)} ${optValueNegated(Opt.B(7))}")
}
"#;
    assert_both_native_streams(
        source,
        b"-1 1 2 3
-2 10 20 30
-1 0 7
-1 0 9
-9 -9 42
-1 -1 7
",
        b"",
    );
}

/// SPEC-1197 (N02)：非空与可空 Copyable `value class` 主体 `when` 支持结构等值匹配、null 前后序及 else 窄化读取。
#[test]
fn copyable_value_class_when_supports_structural_equality_and_null_branches() {
    let source = r#"
value class Tag(val v: Int)
value class Pair(val a: Int, val b: Int)

fun tagNonNull(t: Tag): Int = when (t) {
    Tag(1) -> 10
    Tag(2) -> 20
    else -> t.v
}

fun tagNullable(t: Tag?): Int = when (t) {
    null -> -1
    Tag(1) -> 10
    else -> t.v
}

fun tagNullableLate(t: Tag?): Int = when (t) {
    Tag(1) -> 10
    null -> -1
    else -> t.v
}

fun pairNullable(p: Pair?): Int = when (p) {
    null -> -1
    Pair(1, 2) -> 100
    else -> p.a + p.b
}

fun main(): Unit {
    println("${tagNonNull(Tag(1))} ${tagNonNull(Tag(2))} ${tagNonNull(Tag(5))}")
    println("${tagNullable(Tag(1))} ${tagNullable(Tag(5))} ${tagNullable(null)}")
    println("${tagNullableLate(Tag(1))} ${tagNullableLate(Tag(5))} ${tagNullableLate(null)}")
    println("${pairNullable(Pair(1, 2))} ${pairNullable(Pair(1, 3))} ${pairNullable(null)}")
}
"#;
    assert_both_native_streams(
        source,
        b"10 20 5
10 5 -1
10 5 -1
100 4 -1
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

#[test]
fn nullable_integer_when_supports_range_membership_conditions() {
    assert_both_native_entries(
        r#"
fun afterNull(x: Int?): Int = when (x) {
    null -> -1
    in 1..5 -> 1
    in 6..<9 -> 2
    else -> 0
}

fun beforeNull(x: Int?): Int = when (x) {
    in 1..5 -> 1
    null -> -1
    else -> 0
}

fun negatedRange(x: Long?): Int = when (x) {
    !in 10L..20L -> 1
    else -> 2
}

fun bound(label: String, v: Int): Int {
    println(label)
    return v
}

fun main(): Unit {
    println("${afterNull(null)}:${afterNull(0)}:${afterNull(1)}:${afterNull(5)}:${afterNull(6)}:${afterNull(8)}:${afterNull(9)}")
    println("${beforeNull(null)}:${beforeNull(3)}:${beforeNull(9)}")
    println("${negatedRange(null)}:${negatedRange(10L)}:${negatedRange(25L)}")
    val none: Int? = null
    val r = when (none) {
        in bound("lo", 1)..bound("hi", 5) -> 1
        null -> -1
        else -> 0
    }
    println("order=${r}")
}
"#,
        b"-1:0:1:1:2:2:0\n-1:1:0\n1:2:1\nlo\nhi\norder=-1\n",
    );
}

/// SPEC-1262 (N02)：`String` / `String?` `when` 候选支持非字面量 `+` 拼接表达式。
#[test]
fn string_when_supports_non_literal_concat_candidates_on_both_entries() {
    assert_both_native_entries(
        r#"
fun suffix(own tag: String): String {
    println(tag)
    return tag
}

fun matchNonNull(s: String, prefix: String): Int = when (s) {
    prefix + "-a" -> 1
    prefix + suffix("-b") -> 2
    suffix("pre-") + "c" -> 3
    else -> 0
}

fun matchNullable(s: String?, prefix: String): Int = when (s) {
    null -> -1
    prefix + "-a" -> 1
    prefix + suffix("-b") -> 2
    else -> 0
}

fun main(): Unit {
    println("${matchNonNull("k-a", "k")} ${matchNonNull("k-b", "k")} ${matchNonNull("pre-c", "k")} ${matchNonNull("nope", "k")}")
    println("${matchNullable(null, "k")} ${matchNullable("k-a", "k")} ${matchNullable("k-b", "k")} ${matchNullable("z", "k")}")
}
"#,
        b"-b\n-b\npre-\n-b\npre-\n1 2 3 0\n-b\n-b\n-1 1 2 0\n",
    );
}

#[test]
fn string_when_supports_local_val_candidates_on_both_entries() {
    assert_both_native_entries(
        r#"
fun matchNonNull(s: String, prefix: String): Int {
    val first = prefix + "-a"
    val second = "fixed"
    val code = when (s) {
        first -> 1
        second -> 2
        else -> 0
    }
    println(first)
    return code
}

fun matchNullable(s: String?, prefix: String): Int {
    val target = prefix + "-b"
    val code = when (s) {
        null -> -1
        target -> 2
        else -> 0
    }
    return code
}

fun main(): Unit {
    println("${matchNonNull("k-a", "k")} ${matchNonNull("fixed", "k")} ${matchNonNull("nope", "k")}")
    println("${matchNullable(null, "k")} ${matchNullable("k-b", "k")} ${matchNullable("z", "k")}")
}
"#,
        b"k-a
k-a
k-a
1 2 0
-1 2 0
",
    );
}

#[test]
fn string_when_supports_if_and_when_expr_candidates_on_both_entries() {
    assert_both_native_entries(
        r#"
fun matchNonNull(s: String, flag: Boolean, prefix: String): Int = when (s) {
    "a" -> 1
    if (flag) prefix + "-b" else "c" -> 2
    when (flag) {
        true -> prefix + "-t"
        else -> "f"
    } -> 3
    else -> 0
}

fun matchNullable(s: String?, flag: Boolean, prefix: String): Int = when (s) {
    null -> -1
    if (flag) prefix + "-b" else "c" -> 2
    else -> 0
}

fun main(): Unit {
    println("${matchNonNull("a", false, "k")} ${matchNonNull("k-b", true, "k")} ${matchNonNull("c", false, "k")} ${matchNonNull("k-t", true, "k")} ${matchNonNull("nope", false, "k")}")
    println("${matchNullable(null, true, "k")} ${matchNullable("k-b", true, "k")} ${matchNullable("c", false, "k")} ${matchNullable("z", false, "k")}")
}
"#,
        b"1 2 2 3 0
-1 2 2 0
",
    );
}

#[test]
fn string_when_supports_elvis_and_if_diverging_candidates_on_both_entries() {
    assert_both_native_entries(
        r#"
fun opt(flag: Boolean): String? = if (flag) "x" else null

fun boom(msg: String): Nothing {
    error(msg)
}

fun matchNonNull(s: String, flag: Boolean): Int = when (s) {
    "a" -> 1
    opt(flag) ?: "fallback" -> 2
    if (flag) boom("hit") else "b" -> 3
    else -> 0
}

fun matchNullable(s: String?, flag: Boolean): Int = when (s) {
    null -> -1
    opt(flag) ?: "fallback" -> 2
    else -> 0
}

fun main(): Unit {
    println("${matchNonNull("a", true)} ${matchNonNull("x", true)} ${matchNonNull("fallback", false)} ${matchNonNull("b", false)} ${matchNonNull("z", false)}")
    println("${matchNullable(null, true)} ${matchNullable("x", true)} ${matchNullable("fallback", false)} ${matchNullable("z", false)}")
}
"#,
        b"1 2 2 3 0
-1 2 2 0
",
    );
}

#[test]
fn string_when_supports_direct_diverging_candidates_on_both_entries() {
    assert_both_native_entries(
        r#"
fun matchNonNull(s: String): Int = when (s) {
    "a" -> 1
    return 9 -> 2
    else -> 0
}

fun matchNullable(s: String?): Int = when (s) {
    null -> -1
    "ok" -> 2
    return 7 -> 3
    else -> 0
}

fun main(): Unit {
    println("${matchNonNull("a")} ${matchNonNull("b")}")
    println("${matchNullable(null)} ${matchNullable("ok")} ${matchNullable("z")}")
}
"#,
        b"1 9
-1 2 7
",
    );
}

/// SPEC-1331：分支体为缺 `else` 的 `if` 时，`else ->` 归外层 `when`，两入口运行结果一致。
#[test]
fn else_arrow_after_if_runs_as_the_when_fallback_in_both_entries() {
    assert_both_native_entries(
        r#"fun show(kind: Int, flag: Boolean, deep: Boolean): Unit {
    when (kind) {
        1 -> if (flag) println("one")
        2 -> if (flag) println("two") else println("not two")
        3 -> if (flag) if (deep) println("deep") else println("shallow")
        4 -> when {
            deep -> if (flag) println("inner")
            else -> println("inner else")
        }
        5 -> if (flag) println("five")

        // `else` 归 when，flag 为 false 时上一分支不落到这里
        else ->
            println("other")
    }
}

fun main(): Unit {
    show(1, true, false)
    show(1, false, false)
    show(2, false, false)
    show(3, true, true)
    show(3, true, false)
    show(3, false, false)
    show(4, true, true)
    show(4, false, true)
    show(4, true, false)
    show(5, true, false)
    show(5, false, false)
    show(6, true, false)
    when { false -> if (true) println("bad"); else -> println("inline") }
}
"#,
        b"one\nnot two\ndeep\nshallow\ninner\ninner else\nfive\nother\ninline\n",
    );
}
