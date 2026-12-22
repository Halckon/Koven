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

#[test]
fn nested_map_safe_call_and_field_elvis_short_circuit_and_drop_skipped_owners() {
    assert_both_native_entries(
        r#"class Probe(val tag: String, val score: Int) {
    fun bonus(delta: Int): Int {
        println("bonus:${this.tag}")
        return this.score + delta
    }
    deinit() {
        println("drop:${this.tag}")
    }
}

value class Holder(val opt: Int?)

fun pickMap(k: Int): Int {
    var primary = mutableMapOf<Int, Int>()
    primary.put(1, 0)
    var secondary = mutableMapOf<Int, Int>()
    secondary.put(2, 42)
    return primary[k] ?: secondary[k] ?: -1
}

fun pickMember(firstNull: Boolean, secondNull: Boolean): Int {
    val a: Probe? = if (firstNull) { null } else { Probe("a", 10) }
    val b: Probe? = if (secondNull) { null } else { Probe("b", 20) }
    return a?.score ?: b?.score ?: -2
}

fun pickCall(firstNull: Boolean, secondNull: Boolean): Int {
    val a: Probe? = if (firstNull) { null } else { Probe("ca", 10) }
    val b: Probe? = if (secondNull) { null } else { Probe("cb", 20) }
    return a?.bonus(1) ?: b?.bonus(2) ?: -3
}

fun main(): Unit {
    if (pickMap(1) != 0 || pickMap(2) != 42 || pickMap(3) != -1) { error("map") }
    val m1 = pickMember(false, false)
    val m2 = pickMember(true, false)
    val m3 = pickMember(true, true)
    if (m1 != 10 || m2 != 20 || m3 != -2) { error("member") }

    val c1 = pickCall(false, false)
    val c2 = pickCall(true, false)
    val c3 = pickCall(true, true)
    if (c1 != 11 || c2 != 22 || c3 != -3) { error("call") }

    val h1 = Holder(null)
    val h2 = Holder(7)
    val h3 = Holder(null)
    val f1 = h1.opt ?: h2.opt ?: -4
    val f2 = h1.opt ?: h3.opt ?: -4
    if (f1 != 7 || f2 != -4) { error("field") }
    println("ok")
}
"#,
        b"drop:b
drop:a
drop:b
bonus:ca
drop:cb
drop:ca
bonus:cb
drop:cb
ok
",
    );
}

#[test]
fn copyable_elvis_pure_scalar_binary_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun arithParam(x: Int?, a: Int): Int = x ?: (a * 2 + 1)

fun arithConst(x: Int?): Int = x ?: (1 + 2)

fun bitwiseLocal(x: Int?, mask: Int): Int {
    val local: Int? = x
    return local ?: (mask or 4)
}

fun floatFallback(x: Double?, base: Double): Double = x ?: (base + 1.5)

fun main(): Unit {
    if (arithParam(10, 5) != 10 || arithParam(null, 5) != 11) { error("arithParam") }
    if (arithConst(9) != 9 || arithConst(null) != 3) { error("arithConst") }
    if (bitwiseLocal(8, 1) != 8 || bitwiseLocal(null, 1) != 5) { error("bitwiseLocal") }
    if (floatFallback(2.0, 3.0) != 2.0 || floatFallback(null, 3.0) != 4.5) { error("floatFallback") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn chained_owned_call_elvis_short_circuits_and_drops_once() {
    assert_both_native_entries(
        r#"class Tag(val name: String)

fun makeStr(id: Int, present: Boolean): String? {
    println("str:${id}")
    if (present) { return "v-${id}" }
    return null
}

fun makeTag(id: Int, present: Boolean): Tag? {
    println("tag:${id}")
    if (present) { return Tag("t${id}") }
    return null
}

fun exprChain(a: Boolean, b: Boolean): String = makeStr(1, a) ?: makeStr(2, b) ?: "fb"

fun blockChain(a: Boolean, b: Boolean): String {
    return makeStr(1, a) ?: makeStr(2, b) ?: "bfb"
}

fun localTagChain(a: Boolean, b: Boolean): Unit {
    val t = makeTag(1, a) ?: makeTag(2, b) ?: Tag("tfb")
    println("got:${t.name}")
}

fun main(): Unit {
    println(exprChain(true, true))
    println(exprChain(false, true))
    println(exprChain(false, false))
    println(blockChain(false, true))
    localTagChain(true, true)
    localTagChain(false, true)
    localTagChain(false, false)
}
"#,
        b"str:1
v-1
str:1
str:2
v-2
str:1
str:2
fb
str:1
str:2
v-2
tag:1
got:t1
tag:1
tag:2
got:t2
tag:1
tag:2
got:tfb
",
    );
}

#[test]
fn copyable_elvis_boolean_not_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun notParam(x: Boolean?, flag: Boolean): Boolean = x ?: !flag

fun notLiteral(x: Boolean?): Boolean = x ?: !false

fun doubleNotLocal(x: Boolean?, flag: Boolean): Boolean {
    val local: Boolean? = x
    return local ?: !(!flag)
}

fun main(): Unit {
    if (!notParam(null, false) || notParam(false, false)) { error("notParam") }
    if (!notLiteral(null) || notLiteral(false)) { error("notLiteral") }
    if (doubleNotLocal(null, false) || !doubleNotLocal(null, true)) { error("doubleNotLocal") }
    println("ok")
}
"#,
        b"ok
",
    );
}

#[test]
fn copyable_elvis_comparison_and_logical_binary_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun cmpParam(x: Boolean?, a: Int, b: Int): Boolean = x ?: (a < b)

fun eqParam(x: Boolean?, a: Int, b: Int): Boolean = x ?: (a == b)

fun logicAnd(x: Boolean?, a: Boolean, b: Boolean): Boolean = x ?: (a && b)

fun logicOrLocal(x: Boolean?, a: Boolean, b: Boolean): Boolean {
    val local: Boolean? = x
    return local ?: (a || !b)
}

fun main(): Unit {
    if (!cmpParam(null, 1, 2) || cmpParam(false, 1, 2)) { error("cmpParam") }
    if (!eqParam(null, 5, 5) || eqParam(null, 5, 6)) { error("eqParam") }
    if (logicAnd(null, true, false) || !logicAnd(null, true, true)) { error("logicAnd") }
    if (!logicOrLocal(null, false, false) || logicOrLocal(null, false, true)) { error("logicOrLocal") }
    println("ok")
}
"#,
        b"ok
",
    );
}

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
fn copyable_elvis_field_projection_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"value class Holder(val n: Int)
value class Outer(val inner: Holder)

fun directField(x: Int?, h: Holder): Int = x ?: h.n

fun nestedField(x: Int?, o: Outer): Int = x ?: o.inner.n

fun fieldInBinary(x: Int?, h: Holder): Int = x ?: (h.n + 1)

fun main(): Unit {
    val h = Holder(41)
    val o = Outer(Holder(7))
    if (directField(null, h) != 41 || directField(3, h) != 3) { error("directField") }
    if (nestedField(null, o) != 7 || nestedField(2, o) != 2) { error("nestedField") }
    if (fieldInBinary(null, h) != 42 || fieldInBinary(5, h) != 5) { error("fieldInBinary") }
    println("ok")
}
"#,
        b"ok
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
fn copyable_elvis_checked_conversion_in_binary_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun longConvArith(x: Long?, a: Int): Long = x ?: (a.toLong() + 1L)

fun intConvLocal(x: Int?, b: Long): Int {
    val local: Int? = x
    return local ?: (b.toInt() * 2)
}

fun main(): Unit {
    if (longConvArith(9L, 4) != 9L || longConvArith(null, 4) != 5L) { error("longConvArith") }
    if (intConvLocal(7, 3L) != 7 || intConvLocal(null, 3L) != 6) { error("intConvLocal") }
    println("ok")
}
"#,
        b"ok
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

#[test]
fn copyable_elvis_scalar_call_in_if_fallback_runs_on_both_entries() {
    assert_both_native_entries(
        r#"fun inc(n: Int): Int {
    println("inc:${n}")
    return n + 1
}

fun ifCall(x: Int?, b: Boolean, a: Int): Int = x ?: if (b) inc(a) else 0

fun main(): Unit {
    val r1 = ifCall(9, true, 4)
    val r2 = ifCall(null, false, 4)
    val r3 = ifCall(null, true, 4)
    if (r1 != 9 || r2 != 0 || r3 != 5) { error("results") }
    println("ok")
}
"#,
        b"inc:4
ok
",
    );
}
