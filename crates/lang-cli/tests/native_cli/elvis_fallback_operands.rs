//! SPEC-1318 (N03)：Copyable Elvis 右侧的纯标量调用、`if`、名义与 String 相等。
use super::assert_both_native_entries;

#[test]
fn copyable_elvis_scalar_call_in_binary_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun scale(n: Int): Int {
    println("scale:${n}")
    return n * 3
}

fun check(n: Int): Boolean {
    println("check:${n}")
    return n > 2
}

fun callArith(x: Int?, a: Int): Int = x ?: (scale(a) + 1)

fun callCmp(x: Boolean?, a: Int): Boolean = x ?: (check(a) && a < 10)

fun main(): Unit {
    val r1 = callArith(9, 2)
    val r2 = callArith(null, 2)
    val r3 = callCmp(true, 5)
    val r4 = callCmp(null, 5)
    val r5 = callCmp(null, 1)
    if (r1 != 9 || r2 != 7 || !r3 || !r4 || r5) { error("results") }
    println("ok")
}
"#,
        b"scale:2
check:5
check:1
ok
",
    );
}

#[test]
fn copyable_elvis_construction_with_pure_expr_args_runs_on_both_entries() {
    assert_both_native_entries(
        r#"value class Holder(val n: Int)
value class Point(val x: Int, val y: Int)
value class FlagBox(val ok: Boolean)

fun inc(n: Int): Int {
    println("inc:${n}")
    return n + 1
}

fun pickPoint(p: Point?, a: Int, b: Int): Point = p ?: Point(a + 1, b)

fun pickPointFieldCall(p: Point?, h: Holder, a: Int): Point = p ?: Point(h.n, inc(a))

fun pickFlag(f: FlagBox?, raw: Boolean): FlagBox = f ?: FlagBox(!raw)

fun main(): Unit {
    val h = Holder(10)
    val p1 = pickPoint(null, 2, 5)
    val p2 = pickPoint(Point(9, 8), 2, 5)
    val p3 = pickPointFieldCall(Point(1, 2), h, 10)
    val p4 = pickPointFieldCall(null, h, 10)
    val f1 = pickFlag(null, false)
    val f2 = pickFlag(FlagBox(false), false)
    if (p1.x != 3 || p1.y != 5) { error("p1") }
    if (p2.x != 9 || p2.y != 8) { error("p2") }
    if (p3.x != 1 || p3.y != 2) { error("p3") }
    if (p4.x != 10 || p4.y != 11) { error("p4") }
    if (!f1.ok || f2.ok) { error("flags") }
    println("ok")
}
"#,
        b"inc:10
ok
",
    );
}

#[test]
fn copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries() {
    assert_both_native_entries(
        r#"value class Holder(val n: Int)
value class Point(val x: Int, val y: Int)

fun inc(n: Int): Int {
    println("inc:${n}")
    return n + 1
}

fun opt(n: Int): Int? = if (n > 0) n else null

fun fallbackField(x: Int?, h: Holder): Int {
    val local: Int? = x
    return local ?: inc(h.n)
}

fun fallbackBin(x: Int?, a: Int): Int {
    val local: Int? = x
    return local ?: inc(a + 1)
}

fun leftField(h: Holder): Int = opt(h.n) ?: 0

fun ctorFieldCall(p: Point?, h: Holder): Point = p ?: Point(h.n, inc(h.n))

fun main(): Unit {
    val h = Holder(5)
    if (fallbackField(9, h) != 9 || fallbackField(null, h) != 6) { error("fallbackField") }
    if (fallbackBin(9, 4) != 9 || fallbackBin(null, 4) != 6) { error("fallbackBin") }
    if (leftField(h) != 5 || leftField(Holder(0)) != 0) { error("leftField") }
    val p = ctorFieldCall(null, h)
    if (p.x != 5 || p.y != 6) { error("ctorFieldCall") }
    println("ok")
}
"#,
        b"inc:5
inc:5
inc:5
ok
",
    );
}

#[test]
fn copyable_elvis_nominal_eq_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"enum class Color { Red, Blue }
value class Id(val n: Int)

fun eqColor(x: Boolean?, a: Color, b: Color): Boolean = x ?: (a == b)

fun neColor(x: Boolean?, a: Color): Boolean = x ?: (a != Color.Blue)

fun eqId(x: Boolean?, a: Id, b: Id): Boolean = x ?: (a == b)

fun main(): Unit {
    if (!eqColor(null, Color.Red, Color.Red) || eqColor(null, Color.Red, Color.Blue)) { error("eqColor") }
    if (eqColor(false, Color.Red, Color.Red)) { error("eqColorPresent") }
    if (!neColor(null, Color.Red) || neColor(null, Color.Blue)) { error("neColor") }
    if (!eqId(null, Id(1), Id(1)) || eqId(null, Id(1), Id(2))) { error("eqId") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn copyable_elvis_string_eq_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun eqStr(x: Boolean?, a: String, b: String): Boolean = x ?: (a == b)

fun neStrLit(x: Boolean?, a: String): Boolean = x ?: (a != "no")

fun main(): Unit {
    if (!eqStr(null, "hi", "hi") || eqStr(null, "hi", "bye")) { error("eqStr") }
    if (eqStr(false, "hi", "hi")) { error("eqStrPresent") }
    if (!neStrLit(null, "yes") || neStrLit(null, "no")) { error("neStrLit") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn copyable_elvis_pure_if_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun ifLit(x: Int?, b: Boolean): Int = x ?: if (b) 1 else 2

fun ifArith(x: Int?, a: Int, b: Boolean): Int = x ?: if (b) (a + 1) else (a - 1)

fun ifLocal(x: Int?, a: Int, b: Boolean): Int {
    val local: Int? = x
    return local ?: if (b && a > 0) a * 2 else -1
}

fun main(): Unit {
    if (ifLit(null, true) != 1 || ifLit(null, false) != 2 || ifLit(9, true) != 9) { error("ifLit") }
    if (ifArith(null, 5, true) != 6 || ifArith(null, 5, false) != 4) { error("ifArith") }
    if (ifLocal(null, 3, true) != 6 || ifLocal(null, 0, true) != -1 || ifLocal(8, 3, true) != 8) { error("ifLocal") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn copyable_elvis_nested_if_in_binary_and_ctor_runs_on_both_entries() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)

fun ifInBin(x: Int?, b: Boolean, a: Int): Int = x ?: ((if (b) 1 else 2) + a)

fun ifInCtor(p: Point?, b: Boolean, a: Int): Point = p ?: Point(if (b) a else 0, 1)

fun main(): Unit {
    if (ifInBin(null, true, 10) != 11 || ifInBin(null, false, 10) != 12) { error("ifInBin") }
    if (ifInBin(5, true, 10) != 5) { error("ifInBinPresent") }
    val p1 = ifInCtor(null, true, 7)
    val p2 = ifInCtor(null, false, 7)
    if (p1.x != 7 || p1.y != 1 || p2.x != 0 || p2.y != 1) { error("ifInCtor") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn copyable_elvis_nested_nominal_and_string_eq_in_logical_runs_on_both_entries() {
    assert_both_native_entries(
        r#"enum class Color { Red, Blue }

fun strEqAnd(x: Boolean?, a: String, b: String, flag: Boolean): Boolean =
    x ?: (a == b && flag)

fun enumEqOr(x: Boolean?, c: Color, flag: Boolean): Boolean =
    x ?: (c == Color.Red || flag)

fun main(): Unit {
    if (!strEqAnd(null, "hi", "hi", true) || strEqAnd(null, "hi", "bye", true)) { error("strEqAnd") }
    if (strEqAnd(false, "hi", "hi", true)) { error("strEqAndPresent") }
    if (!enumEqOr(null, Color.Red, false) || enumEqOr(null, Color.Blue, false)) { error("enumEqOr") }
    if (!enumEqOr(null, Color.Blue, true)) { error("enumEqOrFlag") }
    println("ok")
}
"#,
        b"ok
",
    );
}

/// 自有 String 局部的末次使用落在惰性回退里：有值、缺值两条边都恰好析构一次。
#[test]
fn string_equality_fallback_drops_owned_locals_once_on_both_edges() {
    assert_both_native_entries(
        r#"class Guard(val label: String) { deinit() { println("drop ${this.label}") } }

fun check(x: Boolean?, seed: String): Boolean {
    val guard = Guard("guard")
    val left = seed.clone()
    val right = "k".clone()
    val same = x ?: (left == right)
    println("checked")
    return same
}

fun inLoop(x: Boolean?): Int {
    var hits = 0
    for (i in 0..<3) {
        val text = "n${i}"
        if (x ?: (text == "n1" || text == "n2")) { hits = hits + 1 }
    }
    return hits
}

fun main(): Unit {
    println("${check(null, "k")}")
    println("${check(null, "z")}")
    println("${check(false, "k")}")
    println("${inLoop(null)} ${inLoop(true)} ${inLoop(false)}")
}
"#,
        b"checked\ndrop guard\ntrue\nchecked\ndrop guard\nfalse\nchecked\ndrop guard\nfalse\n2 3 0\n",
    );
}

/// 回退中的调用与 `if` 只在缺值边求值，且保持源码顺序。
#[test]
fn fallback_calls_run_only_on_the_absent_edge_in_source_order() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)

fun step(n: Int): Int {
    println("step ${n}")
    return n
}
fun yes(n: Int): Boolean {
    println("yes ${n}")
    return n > 0
}
fun point(p: Point?): Point = p ?: Point(step(1), if (yes(2)) step(3) else step(4))
fun flag(x: Boolean?): Boolean = x ?: (yes(0) && yes(5) || step(6) == 6)

fun main(): Unit {
    val present = point(Point(8, 9))
    println("${present.x} ${present.y}")
    val absent = point(null)
    println("${absent.x} ${absent.y}")
    println("${flag(false)}")
    println("${flag(null)}")
}
"#,
        b"8 9\nstep 1\nyes 2\nstep 3\n1 3\nfalse\nyes 0\nstep 6\ntrue\n",
    );
}

#[test]
fn elvis_in_string_concat_right_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybe(b: Boolean): String? = if (b) "ok" else null

fun call(f: (Boolean) -> String?): String = (f(true) ?: "x") + ":" + (f(false) ?: "none")

fun earlyExit(b1: Boolean, b2: Boolean): String =
    (maybe(b1) ?: "x") + ":" + (maybe(b2) ?: return "early")

fun main(): Unit {
    println(call({ b -> if (b) "ok" else null }))
    println((maybe(true) ?: "x") + ":" + (maybe(false) ?: "none"))
    println((maybe(true) ?: "x") + (maybe(false) ?: "none"))
    println("p:" + ((maybe(true) ?: "x") + ":" + (maybe(false) ?: "y")))
    println(earlyExit(true, true))
    println(earlyExit(true, false))
    println(earlyExit(false, true))
}
"#,
        b"ok:none\nok:none\noknone\np:ok:y\nok:ok\nearly\nx:ok\n",
    );
}
