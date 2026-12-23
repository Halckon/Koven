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
fn owned_call_elvis_accepts_nullable_scalar_arguments_on_both_entries() {
    assert_both_native_entries(
        r#"fun renderOpt(x: Int?): String? = x?.toString()

fun renderFlag(b: Boolean?): String? = b?.toString()

fun fallbackText(x: Int?): String = x?.toString() ?: "missing"

fun main(): Unit {
    val present: Int? = 42
    val absent: Int? = null
    val a = renderOpt(1) ?: "none"
    val b = renderOpt(null) ?: "none"
    val c = renderOpt(present) ?: "none"
    val d = renderOpt(absent) ?: "none"
    println(a)
    println(b)
    println(c)
    println(d)
    println(renderOpt(7) ?: "none")
    println(renderFlag(true) ?: "none")
    println(renderFlag(null) ?: "none")
    println(renderOpt(null) ?: fallbackText(9))
    println(renderOpt(null) ?: fallbackText(null))
}
"#,
        b"1
none
42
none
7
true
none
9
missing
",
    );
}

#[test]
fn owned_call_elvis_runs_inside_string_interpolation_on_both_entries() {
    assert_both_native_entries(
        r#"fun renderOpt(x: Int?): String? = x?.toString()

fun maybeWord(flag: Boolean): String? = if (flag) { "hi" } else { null }

fun fmt(x: Int?): String = "v=${x?.toString() ?: "none"}"

fun main(): Unit {
    val x: Int? = 1
    val y: Int? = null
    val a = "head"
    val b = "tail"
    println("v=${x?.toString() ?: "none"}")
    println("v=${y?.toString() ?: "none"}")
    println("v=${renderOpt(1) ?: "none"}")
    println("v=${maybeWord(true) ?: "none"}")
    val msg = "v=${x?.toString() ?: "none"}"
    println(msg)
    println(fmt(9))
    println(fmt(null))
    println("${a}-${renderOpt(3) ?: "none"}-${renderOpt(null) ?: "empty"}-${b}")
}
"#,
        b"v=1
v=none
v=1
v=hi
v=1
v=9
v=none
head-3-empty-tail
",
    );
}

#[test]
fn owned_call_elvis_runs_in_if_condition_and_when_subject_on_both_entries() {
    assert_both_native_entries(
        r#"fun renderOpt(x: Int?): String? = x?.toString()

fun main(): Unit {
    val target = "2"
    if ((renderOpt(1) ?: "none") == "1") { println("yes") } else { println("no") }
    if ((renderOpt(null) ?: "none") == "none") { println("null-yes") } else { println("null-no") }
    if (target == (renderOpt(2) ?: "none")) { println("eq") } else { println("ne") }
    if (target != (renderOpt(null) ?: "none")) { println("null-ne") } else { println("null-eq") }
    when (renderOpt(2) ?: "none") {
        "2" -> println("two")
        else -> println("other")
    }
    when (renderOpt(null) ?: "none") {
        "none" -> println("fallback")
        else -> println("other")
    }
}
"#,
        b"yes
null-yes
eq
null-ne
two
fallback
",
    );
}

#[test]
fn owned_call_elvis_accepts_closed_string_literal_borrow_argument_on_both_entries() {
    assert_both_native_entries(
        r#"fun greet(name: String): String? = if (name == "") { null } else { "hi:${name}" }

fun main(): Unit {
    val g = greet("koven") ?: "anon"
    println(g)
    println(greet("") ?: "anon")
    println("msg=${greet("ada") ?: "anon"}")
    if ((greet("bob") ?: "anon") == "hi:bob") { println("if-ok") }
    when (greet("") ?: "anon") {
        "anon" -> println("when-ok")
        else -> println("when-bad")
    }
}
"#,
        b"hi:koven
anon
msg=hi:ada
if-ok
when-ok
",
    );
}

#[test]
fn copyable_elvis_admits_field_and_expr_arg_construction_fallbacks_on_both_entries() {
    assert_both_native_entries(
        r#"value class Pair(val a: Int, val b: Int)
value class Holder(val v: Int, val p: Pair)

fun pickScalar(x: Int?, h: Holder): Int = x ?: h.v

fun pickScalarPlus(x: Int?, h: Holder): Int = (x ?: h.v) + 1

fun pickNestedField(x: Int?, h: Holder): Int = x ?: h.p.b

fun pickPair(x: Pair?, h: Holder): Pair = x ?: h.p

fun pickPairExpr(x: Pair?, k: Int): Pair = x ?: Pair(k + 1, k * 2)

fun main(): Unit {
    val h = Holder(7, Pair(11, 22))
    println(pickScalar(null, h).toString())
    println(pickScalar(3, h).toString())
    println(pickScalarPlus(null, h).toString())
    println(pickNestedField(null, h).toString())
    val p1 = pickPair(null, h)
    val p2 = pickPair(Pair(1, 2), h)
    val p3 = pickPairExpr(null, 4)
    val p4 = pickPairExpr(Pair(9, 8), 4)
    println("${p1.a},${p1.b}")
    println("${p2.a},${p2.b}")
    println("${p3.a},${p3.b}")
    println("${p4.a},${p4.b}")
}
"#,
        b"7
3
8
22
11,22
1,2
5,8
9,8
",
    );
}

#[test]
fn copyable_scalar_binary_elvis_admits_conversions_calls_and_fields_on_both_entries() {
    assert_both_native_entries(
        r#"value class Box(val v: Int)

fun doubleAdd(k: Int): Int = k * 2 + 1

fun withConv(x: Int?, y: Long): Int = x ?: (y.toInt() + 1)

fun withCall(x: Int?, k: Int): Int = x ?: (doubleAdd(k) + 2)

fun withField(x: Int?, b: Box): Int = x ?: (b.v * 3)

fun main(): Unit {
    val b = Box(4)
    println(withConv(null, 5L).toString())
    println(withConv(9, 5L).toString())
    println(withCall(null, 3).toString())
    println(withCall(8, 3).toString())
    println(withField(null, b).toString())
    println(withField(7, b).toString())
}
"#,
        b"6
9
9
8
12
7
",
    );
}

#[test]
fn owned_call_elvis_runs_in_var_init_and_expr_body_equality_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybeText(k: Int): String? = if (k > 0) "ok" else null

fun initVar(k: Int): String {
    var s = maybeText(k) ?: "no"
    return s
}

fun isOk(k: Int): Boolean = (maybeText(k) ?: "no") == "ok"

fun isTarget(k: Int, target: String): Boolean = target == (maybeText(k) ?: "no")

fun main(): Unit {
    println(initVar(1))
    println(initVar(0))
    println(isOk(1).toString())
    println(isOk(0).toString())
    println(isTarget(1, "ok").toString())
    println(isTarget(0, "no").toString())
}
"#,
        b"ok
no
true
false
true
true
",
    );
}

#[test]
fn owned_call_elvis_runs_in_var_assignment_and_arg_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybeWord(k: Int): String? = if (k > 0) "ok" else null

fun wrap(s: String): String = "[${s}]"

fun assignDirect(k: Int): String {
    var s = "init"
    s = maybeWord(k) ?: "no"
    return s
}

fun assignCallArg(k: Int): String {
    var out = ""
    out = wrap(maybeWord(k) ?: "none")
    return out
}

fun assignInterp(k: Int): String {
    var out = ""
    out = "v=${maybeWord(k) ?: "empty"}"
    return out
}

fun main(): Unit {
    println(assignDirect(1))
    println(assignDirect(0))
    println(assignCallArg(1))
    println(assignCallArg(0))
    println(assignInterp(1))
    println(assignInterp(0))
}
"#,
        b"ok
no
[ok]
[none]
v=ok
v=empty
",
    );
}

#[test]
fn owned_call_elvis_runs_in_expr_body_if_and_when_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybeTag(k: Int): String? = if (k > 0) "ok" else null

fun pickIf(k: Int): String = if (k >= 0) maybeTag(k) ?: "zero" else "neg"

fun pickWhen(k: Int): String = when {
    k > 0 -> maybeTag(k) ?: "pos-miss"
    k == 0 -> maybeTag(k) ?: "zero"
    else -> "neg"
}

fun main(): Unit {
    println(pickIf(1))
    println(pickIf(0))
    println(pickIf(-1))
    println(pickWhen(2))
    println(pickWhen(0))
    println(pickWhen(-3))
}
"#,
        b"ok
zero
neg
ok
zero
neg
",
    );
}

#[test]
fn copyable_scalar_elvis_admits_pure_if_fallback_on_both_entries() {
    assert_both_native_entries(
        r#"fun pickIf(x: Int?, flag: Boolean, a: Int, b: Int): Int = x ?: if (flag) a else b

fun pickIfArith(x: Int?, k: Int): Int = x ?: if (k > 0) k + 1 else -k

fun main(): Unit {
    println(pickIf(null, true, 10, 20).toString())
    println(pickIf(null, false, 10, 20).toString())
    println(pickIf(7, false, 10, 20).toString())
    println(pickIfArith(null, 3).toString())
    println(pickIfArith(null, -4).toString())
    println(pickIfArith(9, -4).toString())
}
"#,
        b"10
20
7
4
4
9
",
    );
}

#[test]
fn copyable_scalar_elvis_admits_pure_when_fallback_on_both_entries() {
    assert_both_native_entries(
        r#"fun pickWhen(x: Int?, k: Int): Int = x ?: when (k) {
    0 -> 10
    1 -> 20
    else -> 30
}

fun pickWhenNoSubject(x: Int?, k: Int): Int = x ?: when {
    k > 0 -> k + 100
    k == 0 -> 0
    else -> -k
}

fun pickWhenInArith(x: Int?, k: Int): Int = x ?: (when (k) {
    0 -> 10
    else -> 20
} + 1)

fun main(): Unit {
    println(pickWhen(null, 0).toString())
    println(pickWhen(null, 1).toString())
    println(pickWhen(null, 9).toString())
    println(pickWhen(7, 0).toString())
    println(pickWhenNoSubject(null, 5).toString())
    println(pickWhenNoSubject(null, 0).toString())
    println(pickWhenNoSubject(null, -4).toString())
    println(pickWhenInArith(null, 0).toString())
    println(pickWhenInArith(null, 2).toString())
    println(pickWhenInArith(3, 2).toString())
}
"#,
        b"10
20
30
7
105
0
4
11
21
3
",
    );
}

#[test]
fn copyable_non_scalar_elvis_admits_if_and_when_fallbacks_on_both_entries() {
    assert_both_native_entries(
        r#"value class Pair(val a: Int, val b: Int)

fun pickPairIf(p: Pair?, flag: Boolean): Pair = p ?: if (flag) Pair(1, 2) else Pair(3, 4)

fun pickPairWhen(p: Pair?, k: Int): Pair = p ?: when (k) {
    0 -> Pair(10, 20)
    else -> Pair(30, 40)
}

fun main(): Unit {
    val r1 = pickPairIf(null, true)
    val r2 = pickPairIf(null, false)
    val r3 = pickPairIf(Pair(7, 8), false)
    val r4 = pickPairWhen(null, 0)
    val r5 = pickPairWhen(null, 2)
    val r6 = pickPairWhen(Pair(5, 6), 2)
    println("${r1.a}:${r1.b}")
    println("${r2.a}:${r2.b}")
    println("${r3.a}:${r3.b}")
    println("${r4.a}:${r4.b}")
    println("${r5.a}:${r5.b}")
    println("${r6.a}:${r6.b}")
}
"#,
        b"1:2
3:4
7:8
10:20
30:40
5:6
",
    );
}

#[test]
fn copyable_elvis_admits_if_and_when_on_lhs_on_both_entries() {
    assert_both_native_entries(
        r#"fun pickIfLhs(flag: Boolean, x: Int?): Int = (if (flag) x else null) ?: 0

fun pickIfLhsNonNull(flag: Boolean, a: Int, b: Int?): Int = (if (flag) a else b) ?: 99

fun pickWhenLhs(k: Int, x: Int?): Int = (when (k) {
    0 -> x
    1 -> 42
    else -> null
}) ?: -1

fun main(): Unit {
    println(pickIfLhs(true, 7).toString())
    println(pickIfLhs(true, null).toString())
    println(pickIfLhs(false, 7).toString())
    println(pickIfLhsNonNull(true, 5, null).toString())
    println(pickIfLhsNonNull(false, 5, 8).toString())
    println(pickIfLhsNonNull(false, 5, null).toString())
    println(pickWhenLhs(0, 12).toString())
    println(pickWhenLhs(0, null).toString())
    println(pickWhenLhs(1, null).toString())
    println(pickWhenLhs(3, 12).toString())
}
"#,
        b"7
0
0
5
8
99
12
-1
42
-1
",
    );
}

#[test]
fn copyable_elvis_admits_field_cond_and_expr_when_subject_on_both_entries() {
    assert_both_native_entries(
        r#"value class FlagBox(val flag: Boolean, val k: Int)

fun pickFieldCond(x: Int?, b: FlagBox): Int = x ?: if (b.flag) 10 else 20

fun pickWhenExprSubject(x: Int?, k: Int): Int = x ?: when (k + 1) {
    1 -> 10
    2 -> 20
    else -> 30
}

fun pickWhenFieldSubject(x: Int?, b: FlagBox): Int = x ?: when (b.k) {
    0 -> 100
    else -> 200
}

fun main(): Unit {
    println(pickFieldCond(null, FlagBox(true, 0)).toString())
    println(pickFieldCond(null, FlagBox(false, 0)).toString())
    println(pickFieldCond(7, FlagBox(true, 0)).toString())
    println(pickWhenExprSubject(null, 0).toString())
    println(pickWhenExprSubject(null, 1).toString())
    println(pickWhenExprSubject(null, 5).toString())
    println(pickWhenFieldSubject(null, FlagBox(false, 0)).toString())
    println(pickWhenFieldSubject(null, FlagBox(false, 3)).toString())
    println(pickWhenFieldSubject(9, FlagBox(false, 0)).toString())
}
"#,
        b"10
20
7
10
20
30
100
200
9
",
    );
}

#[test]
fn copyable_elvis_admits_nested_elvis_in_if_and_arith_fallbacks_on_both_entries() {
    assert_both_native_entries(
        r#"fun pickNestedIf(x: Int?, y: Int?, flag: Boolean): Int = x ?: if (flag) (y ?: 5) else 0

fun pickNestedArith(x: Int?, y: Int?): Int = x ?: ((y ?: 5) + 1)

fun main(): Unit {
    println(pickNestedIf(null, null, true).toString())
    println(pickNestedIf(null, 8, true).toString())
    println(pickNestedIf(null, 8, false).toString())
    println(pickNestedIf(3, null, true).toString())
    println(pickNestedArith(null, null).toString())
    println(pickNestedArith(null, 10).toString())
    println(pickNestedArith(4, null).toString())
}
"#,
        b"5
8
0
3
6
11
4
",
    );
}

#[test]
fn copyable_elvis_admits_scalar_call_expr_args_on_both_entries() {
    assert_both_native_entries(
        r#"fun double(v: Int): Int = v * 2

fun pickCallExprArg(x: Int?, k: Int): Int = x ?: (double(k + 1) + 1)

fun pickNestedCallArg(x: Int?, y: Int?): Int = x ?: double(y ?: 4)

fun main(): Unit {
    println(pickCallExprArg(null, 3).toString())
    println(pickCallExprArg(7, 3).toString())
    println(pickNestedCallArg(null, null).toString())
    println(pickNestedCallArg(null, 6).toString())
    println(pickNestedCallArg(5, 6).toString())
}
"#,
        b"9
7
8
12
5
",
    );
}

#[test]
fn owned_call_elvis_runs_in_string_concat_and_var_assign_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybeStr(k: Int): String? = if (k == 0) null else "ok"

fun fmt(k: Int): String = (maybeStr(k) ?: "x") + "!"

fun fmtAssign(k: Int): String {
    var out = "init"
    out = (maybeStr(k) ?: "b") + "!"
    return out
}

fun main(): Unit {
    println(fmt(0))
    println(fmt(1))
    println(fmtAssign(0))
    println(fmtAssign(1))
}
"#,
        b"x!
ok!
b!
ok!
",
    );
}

#[test]
fn copyable_elvis_admits_if_and_when_block_val_fallbacks_on_both_entries() {
    assert_both_native_entries(
        r#"fun pickIfBlockVal(x: Int?, flag: Boolean, k: Int): Int = x ?: if (flag) {
    val t = k + 1
    t * 2
} else {
    0
}

fun pickWhenBlockVal(x: Int?, k: Int): Int = x ?: when (k) {
    0 -> {
        val base = 10
        base + 5
    }
    else -> 1
}

fun main(): Unit {
    println(pickIfBlockVal(null, true, 3).toString())
    println(pickIfBlockVal(null, false, 3).toString())
    println(pickIfBlockVal(9, true, 3).toString())
    println(pickWhenBlockVal(null, 0).toString())
    println(pickWhenBlockVal(null, 2).toString())
    println(pickWhenBlockVal(4, 0).toString())
}
"#,
        b"8
0
9
15
1
4
",
    );
}

#[test]
fn boolean_elvis_admits_copyable_field_projections_in_logic_and_comparisons_on_both_entries() {
    assert_both_native_entries(
        r#"value class Gate(val flag: Boolean, val k: Int)

fun checkGate(x: Boolean?, g: Gate): Boolean = x ?: (!g.flag && g.k > 0)

fun pickByGate(x: Int?, g: Gate): Int = x ?: if (g.k > 0) 10 else 20

fun main(): Unit {
    println(checkGate(null, Gate(false, 3)).toString())
    println(checkGate(null, Gate(true, 3)).toString())
    println(checkGate(null, Gate(false, 0)).toString())
    println(checkGate(true, Gate(true, 0)).toString())
    println(pickByGate(null, Gate(false, 2)).toString())
    println(pickByGate(null, Gate(false, 0)).toString())
    println(pickByGate(7, Gate(false, 0)).toString())
}
"#,
        b"true
false
false
true
10
20
7
",
    );
}

#[test]
fn boolean_elvis_admits_nested_checked_div_elvis_in_comparison_on_both_entries() {
    assert_both_native_entries(
        r#"fun checkDiv(ok: Boolean?, a: Int, b: Int): Boolean = ok ?: ((a.checkedDiv(b) ?: 0) > 1)

fun main(): Unit {
    println(checkDiv(null, 10, 2).toString())
    println(checkDiv(null, 10, 0).toString())
    println(checkDiv(true, 10, 0).toString())
    println(checkDiv(false, 10, 2).toString())
}
"#,
        b"true
false
true
false
",
    );
}

/// SPEC-1249 (N03)：链式 owned 调用 Elvis 汇合（`f(a) ?: g(b) ?: "c"`）短路求值且只释放一次。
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
fn parenthesized_owned_call_elvis_runs_in_var_init_and_reassignment_on_both_entries() {
    assert_both_native_entries(
        r#"fun maybeWord(k: Int): String? = if (k > 0) "ok" else null

fun wrap(s: String): String = "[${s}]"

fun initParenVar(k: Int): String {
    var s = (maybeWord(k) ?: "no")
    return s
}

fun assignParenDirect(k: Int): String {
    var s = "init"
    s = (maybeWord(k) ?: "no")
    return s
}

fun assignParenNested(k: Int): String {
    var s = "init"
    s = ((wrap((maybeWord(k) ?: "none"))))
    return s
}

fun returnParen(k: Int): String {
    return (maybeWord(k) ?: "ret")
}

fun main(): Unit {
    println(initParenVar(1))
    println(initParenVar(0))
    println(assignParenDirect(1))
    println(assignParenDirect(0))
    println(assignParenNested(1))
    println(assignParenNested(0))
    println(returnParen(1))
    println(returnParen(0))
}
"#,
        b"ok
no
ok
no
[ok]
[none]
ok
ret
",
    );
}

#[test]
fn deeply_parenthesized_copyable_fallback_exceeds_64_layers_on_both_entries() {
    let open = "(".repeat(65);
    let close = ")".repeat(65);
    let source = format!(
        r#"value class Pair(val a: Int, val b: Int)

fun pickPairDeep(x: Pair?, k: Int): Pair = x ?: Pair({open}k{close}, 0)

fun main(): Unit {{
    val p1 = pickPairDeep(null, 42)
    val p2 = pickPairDeep(Pair(7, 8), 42)
    println("${{p1.a}},${{p1.b}}")
    println("${{p2.a}},${{p2.b}}")
}}
"#
    );
    assert_both_native_entries(&source, b"42,0\n7,8\n");
}
