//! SPEC-0964：owned Elvis 结果作调用实参、在循环体内汇合，以及回退读取另一已收窄局部。
use super::assert_both_native_entries;

/// 供各用例共用的可空 String / 普通类生产者与借用、own 形参消费者。
const PRELUDE: &str = r#"
class Tag(val name: String)
fun find(k: Int): String? {
    if (k == 0) { return null }
    return "f" + "${k}"
}
fun tag(k: Int): Tag? {
    if (k == 0) { return null }
    return Tag("t" + "${k}")
}
fun show(s: String) { println("show " + s) }
fun take(own s: String) { println("take " + s) }
fun both(n: Int, s: String) { println("${n} " + s) }
fun wrap(s: String): String = "[" + s + "]"
fun tagName(t: Tag): String = t.name.clone()
"#;

fn program(body: &str) -> String {
    format!("{PRELUDE}{body}")
}

/// Elvis 直接作外部函数、借用形参、own 形参、前置标量实参之后与嵌套调用的实参；`return`
/// 与表达式体中的包裹调用同样准入。左侧调用只求值一次，回退只在缺值时求值。
#[test]
fn elvis_call_argument_delivers_the_joined_value() {
    assert_both_native_entries(
        &program(
            r#"
fun r(k: Int): String { return wrap(find(k) ?: "w") }
fun e(k: Int): String = wrap(find(k) ?: "e")
fun main() {
    println(find(0) ?: "missing")
    println(find(1) ?: "m1")
    show(find(0) ?: "x")
    show(find(2) ?: "x")
    take(find(0) ?: "y")
    take(find(3) ?: "y")
    both(7, find(0) ?: "z")
    println(tagName(tag(0) ?: Tag("dflt")))
    println(tagName(tag(4) ?: Tag("dflt")))
    println(find(0) ?: "a" + "b")
    println((find(5)) ?: "p")
    val t = find(0)
    println(t ?: "named")
    println(r(0))
    println(r(1))
    println(e(0))
    println(e(2))
}
"#,
        ),
        b"missing\nf1\nshow x\nshow f2\ntake y\ntake f3\n7 z\ndflt\nt4\nab\nf5\nnamed\n[w]\n[f1]\n[e]\n[f2]\n",
    );
}

/// String 与普通类载荷的 Elvis 在 while、区间与列表 for、loop、嵌套循环中逐轮汇合；
/// 汇合之后的 break / continue 与具名可空局部作左侧同样可用。
#[test]
fn elvis_joins_inside_loop_bodies() {
    assert_both_native_entries(
        &program(
            r#"
fun main() {
    var i = 0
    while (i < 3) {
        val s = find(i) ?: "none"
        println(s)
        i = i + 1
    }
    val words = listOf("a", "bb")
    for (w in words) {
        val s = find(0) ?: w + "!"
        println(s)
    }
    for (k in 0..3) {
        val s = find(k) ?: "n${k}"
        println(s)
        if (k == 1) { break }
    }
    var j = 0
    loop {
        val t = tag(j) ?: Tag("lt")
        println(t.name)
        j = j + 1
        if (j > 1) { break }
    }
    for (a in 0..1) {
        for (b in 0..1) {
            val n = a * b
            println(find(n) ?: "z")
        }
    }
    var m = 0
    while (m < 3) {
        val n = m
        m = m + 1
        val s = find(n) ?: "skip"
        if (m == 1) { continue }
        println(s)
    }
    for (q in 0..1) {
        val o = find(q)
        val s = o ?: "x${q}"
        show(s)
    }
}
"#,
        ),
        b"none\nf1\nf2\na!\nbb!\nn0\nf1\nlt\nt1\nz\nz\nz\nf1\nf1\nf2\nshow x0\nshow f1\n",
    );
}

/// 回退读取另一已收窄的可空局部：该局部的最后一次使用在回退里时，前端在存在边的分支出口
/// 结束它，两条边离开时活动视图一致。具名与调用临时值左侧、循环体内、调用实参、分支内
/// 收窄与回退借用普通类局部都可构建；该局部之后仍被使用时两条边都不结束其视图。
#[test]
fn elvis_fallback_reads_another_narrowed_local() {
    assert_both_native_entries(
        &program(
            r##"
fun named(k: Int): String {
    val kept = find(1)
    if (kept == null) { return "early" }
    val other = find(k)
    return other ?: kept + "!"
}
fun call(k: Int): String {
    val kept = find(1)
    if (kept == null) { return "early" }
    return find(k) ?: kept + "?"
}
fun later(k: Int): String {
    val kept = find(1)
    if (kept == null) { return "early" }
    val s = find(k) ?: kept + "#"
    println(s)
    return kept
}
fun scoped(k: Int): String {
    val kept = find(2)
    if (kept != null) {
        val s = find(k) ?: kept + "%"
        return s
    }
    return "none"
}
fun looped() {
    val kept = find(1)
    if (kept == null) { return }
    for (i in 0..2) {
        val s = find(i) ?: kept + "@"
        println(s)
    }
    println(find(0) ?: kept + "&")
}
fun classField(k: Int): String {
    val h = Tag("h" + "x")
    return find(k) ?: tagName(h) + "!"
}
fun branchReturn(own o: String?, c: Boolean): String {
    val p: String? = find(1)
    if (p != null) {
        if (c) {
            return o ?: "x"
        }
    }
    if (p != null) { println(p) }
    return "tail"
}
fun main() {
    println(named(0))
    println(named(3))
    println(call(0))
    println(call(4))
    println(later(0))
    println(scoped(0))
    println(scoped(5))
    looped()
    println(classField(0))
    println(classField(6))
    println(branchReturn(null, true))
    println(branchReturn("o" + "k", true))
    println(branchReturn(null, false))
}
"##,
        ),
        b"f1!\nf3\nf1?\nf4\nf1#\nf1\nf2%\nf5\nf1@\nf1\nf2\nf1&\nhx!\nf6\nx\nok\nf1\ntail\n",
    );
}

/// 复审回归：左侧与回退都是带输出标记的调用，逐行核对求值次数与顺序。左侧恰好求值一次；
/// 回退只在缺值时、且在左侧之后求值；汇合值交付给消费者之前两侧都已求值完毕。覆盖调用实参
/// （含前置标量实参）、普通类载荷、循环体与 return 中的包裹调用。
#[test]
fn elvis_evaluates_left_once_and_fallback_only_after_absence() {
    assert_both_native_entries(
        &program(
            r#"
fun lf(k: Int): String? {
    println("L${k}")
    if (k == 0) { return null }
    return "l" + "${k}"
}
fun rf(k: Int): String {
    println("R${k}")
    return "r" + "${k}"
}
fun lt(k: Int): Tag? {
    println("LT${k}")
    if (k == 0) { return null }
    return Tag("lt" + "${k}")
}
fun rt(k: Int): Tag {
    println("RT${k}")
    return Tag("rt" + "${k}")
}
fun ret(k: Int): String { return wrap(lf(k) ?: rf(k)) }
fun main() {
    show(lf(0) ?: rf(0))
    show(lf(1) ?: rf(1))
    both(7, lf(0) ?: rf(2))
    println(tagName(lt(0) ?: rt(3)))
    println(tagName(lt(4) ?: rt(4)))
    var i = 0
    while (i < 2) {
        val s = lf(i) ?: rf(i)
        println(s)
        i = i + 1
    }
    for (k in 0..1) {
        take(lf(k) ?: rf(k))
    }
    println(ret(0))
    println(ret(5))
}
"#,
        ),
        b"L0\nR0\nshow r0\nL1\nshow l1\nL0\nR2\n7 r2\nLT0\nRT3\nrt3\nLT4\nlt4\n\
L0\nR0\nr0\nL1\nl1\nL0\nR0\ntake r0\nL1\ntake l1\nL0\nR0\n[r0]\nL5\n[l5]\n",
    );
}

/// SPEC-1193 (N03)：表达式体中的 `own String?` / `own Box?` 形参 Elvis 支持直接返回汇合。
#[test]
fn expression_body_owned_parameter_elvis_joins_string_and_class_fallbacks() {
    assert_both_native_entries(
        r#"
class Box(val v: Int)
fun strOr(own s: String?): String = s ?: "fallback"
fun interpOr(own s: String?): String = s ?: "a-${1}"
fun boxOr(own b: Box?): Box = b ?: Box(9)
fun main() {
    println("${strOr("ok")} ${strOr(null)}")
    println("${interpOr("ok")} ${interpOr(null)}")
    println("${boxOr(Box(2)).v} ${boxOr(null).v}")
}
"#,
        b"ok fallback\nok a-1\n2 9\n",
    );
}

/// SPEC-1196 (N03)：`Int?` / `Int` 安全一元整数操作（`toLong` / `inv` / `toByteOrNull`）与 Elvis / 链式安全调用。
#[test]
fn safe_unary_integer_operations_support_nullable_and_non_null_receivers() {
    assert_both_native_entries(
        r#"
fun toLongOr(x: Int?): Int {
    val a = x?.toLong() ?: -1L
    return a.toInt()
}
fun invOr(x: Int?): Int = x?.inv() ?: 0
fun byteOrNull(x: Int?): Int {
    val b = x?.toByteOrNull()
    return b?.toInt() ?: -1
}
fun nonNullToLong(n: Int): Int {
    val a = n?.toLong() ?: -1L
    return a.toInt()
}
fun main() {
    println("${toLongOr(3)} ${toLongOr(null)} ${invOr(0)} ${invOr(null)} ${byteOrNull(12)} ${byteOrNull(999)} ${byteOrNull(null)} ${nonNullToLong(7)}")
}
"#,
        b"3 -1 -1 0 12 -1 -1 7\n",
    );
}

#[test]
fn initialized_local_nullable_scalars_accept_signed_literal_fallbacks() {
    super::assert_both_native_entries(
        r#"fun main() {
    val lAbsent: Long? = null
    val lZero: Long? = 0L
    val dAbsent: Double? = null
    val dPresent: Double? = 1.25
    val fAbsent: Float? = null
    val fPresent: Float? = 2.5f
    val iAbsent: Int? = null
    val iPresent: Int? = 7
    println("${iAbsent ?: -3},${iPresent ?: -3},${lAbsent ?: -5L},${lZero ?: -5L}")
    println("${dAbsent ?: -2.5},${dPresent ?: -2.5},${fAbsent ?: -1.5f},${fPresent ?: -1.5f}")
}
"#,
        b"-3,7,-5,0\n-2.5,1.25,-1.5,2.5\n",
    );
}

#[test]
fn nullable_scalar_parameter_elvis_accepts_signed_literal_fallbacks() {
    super::assert_both_native_entries(
        r#"fun intOr(a: Int?): Int = a ?: -9
fun longOr(a: Long?): Long = a ?: -12L
fun doubleOr(a: Double?): Double = a ?: -3.5
fun floatOr(a: Float?): Float = a ?: -1.25f
fun main() {
    println("${intOr(null)},${intOr(4)},${longOr(null)},${longOr(8L)}")
    println("${doubleOr(null)},${doubleOr(0.5)},${floatOr(null)},${floatOr(2.0f)}")
}
"#,
        b"-9,4,-12,8\n-3.5,0.5,-1.25,2.0\n",
    );
}

/// SPEC-1217 (L20)：Copyable 标量 Elvis 右侧支持纯标量算术回退表达式（含嵌套与一元负号，且仅在左侧为 null 时求值）。
#[test]
fn copyable_elvis_supports_scalar_binary_arithmetic_fallback() {
    super::assert_both_native_entries(
        r#"
fun divOrNext(a: Int, b: Int): Int = a.checkedDiv(b) ?: (a + 1)

fun addOrScaled(a: Int, b: Int, c: Int): Int = a.checkedPlus(b) ?: (a - c * 2)

fun paramOrNeg(x: Int?, y: Int): Int = x ?: (-y + 10)

fun main(): Unit {
    println("${divOrNext(10, 2)} ${divOrNext(10, 0)}")
    println("${addOrScaled(3, 4, 1)} ${addOrScaled(2147483647, 1, 3)}")
    println("${paramOrNeg(7, 3)} ${paramOrNeg(null, 3)}")
}
"#,
        b"5 11\n7 2147483641\n7 7\n",
    );
}

/// SPEC-1218 (L20)：Copyable 标量 Elvis 右侧支持顶层一元正负号与整数位运算回退表达式。
#[test]
fn copyable_elvis_supports_scalar_unary_and_bitwise_fallbacks() {
    super::assert_both_native_entries(
        r#"
fun divOrNeg(a: Int, b: Int): Int = a.checkedDiv(b) ?: (-a)

fun maskFallback(a: Int?, b: Int): Int = a ?: (b and 7)

fun shiftFallback(a: Int?, b: Int): Int = a ?: ((b shl 1) or 1)

fun main(): Unit {
    println("${divOrNeg(10, 2)} ${divOrNeg(10, 0)}")
    println("${maskFallback(null, 15)} ${maskFallback(2, 15)}")
    println("${shiftFallback(null, 4)} ${shiftFallback(3, 4)}")
}
"#,
        b"5 -10
7 2
9 3
",
    );
}

/// SPEC-1219 (N03/L20)：`Boolean?` Elvis 右侧支持纯逻辑非、标量比较与逻辑与/或回退。
#[test]
fn nullable_boolean_elvis_supports_not_comparison_and_logical_fallbacks() {
    super::assert_both_native_entries(
        r#"
fun orNot(a: Boolean?, b: Boolean): Boolean = a ?: !b

fun orPositive(a: Boolean?, x: Int): Boolean = a ?: (x > 0)

fun orInBounds(a: Boolean?, x: Int, limit: Int): Boolean = a ?: (x >= 0 && x < limit)

fun main(): Unit {
    println("${orNot(null, true)} ${orNot(true, true)}")
    println("${orPositive(null, 3)} ${orPositive(false, 3)}")
    println("${orInBounds(null, 4, 10)} ${orInBounds(null, 12, 10)} ${orInBounds(true, 12, 10)}")
}
"#,
        b"false true
true false
true false true
",
    );
}

/// SPEC-1192 (N03)：`String?.clone()` 与非空 `String` 上的 `?.clone()` 在借用形参、局部、临时值与 Elvis 路径上均可正确 lowering。
#[test]
fn safe_string_clone_lowers_nullable_and_non_null_receivers() {
    assert_both_native_entries(
        r#"
fun cloneOpt(s: String?): String? = s?.clone()
fun cloneOr(s: String?): String = s?.clone() ?: "none"
fun cloneNonNull(s: String): String = s?.clone() ?: "none"
fun make(flag: Boolean): String? {
    if (flag) { return "hi" }
    return null
}
fun main() {
    val a: String? = "abc"
    val b: String? = null
    val c1 = cloneOpt(a)
    val c2 = cloneOpt(b)
    println("${c1 != null} ${c2 == null}")
    println("${cloneOr(a)} ${cloneOr(b)}")
    val t1 = make(true)?.clone() ?: "m"
    val t2 = make(false)?.clone() ?: "m"
    println("${t1} ${t2}")
    println(cloneNonNull("ok"))
    println(a ?: "still")
}
"#,
        b"true true\nabc none\nhi m\nok\nabc\n",
    );
}

/// SPEC-1194 (N03)：Elvis 左侧普通调用传入借用 `String?` / `String` 具名局部实参（`cloneOpt(a) ?: "x"`）。
#[test]
fn owned_elvis_accepts_borrowed_string_call_argument() {
    assert_both_native_entries(
        r#"
fun cloneOpt(s: String?): String? = s?.clone()
fun main() {
    val a: String? = "abc"
    val b: String? = null
    val c1 = cloneOpt(a) ?: "x"
    val c2 = cloneOpt(b) ?: "x"
    println("${c1} ${c2}")
    println("${cloneOpt(a) ?: "y"}")
    println("${cloneOpt(b) ?: "y"}")
    println(a ?: "still")
}
"#,
        b"abc x\nabc\ny\nabc\n",
    );
}

/// SPEC-1335 G3：Elvis 表达式作为调用实参出现在 `if`/`when` 条件、前缀与二元运算中（含 `borrow`/`own` 形参与 `deinit`）。
#[test]
fn elvis_call_argument_in_conditions_and_binary_expressions() {
    assert_both_native_entries(
        r#"
class R(val x: Int, val tag: String) {
    deinit() { println("drop:" + this.tag) }
}

fun mk(flag: Boolean, own t: String): R? = if (flag) R(1, t) else null
fun read(r: R): Int = r.x
fun take(own r: R): Int = r.x
fun isNine(r: R): Boolean = r.x == 9
fun findStr(flag: Boolean): String? = if (flag) "hi" else null
fun strLen(s: String): Int = s.length

fun main(): Unit {
    if (read(mk(false, "a") ?: R(9, "f1")) == 9) { println("eq_lhs") }
    if (9 == read(mk(false, "b") ?: R(9, "f2"))) { println("eq_rhs") }
    if (isNine(mk(false, "c") ?: R(9, "f3"))) { println("cond_call") }
    if (!isNine(mk(true, "p4") ?: R(9, "f4"))) { println("prefix_not") }
    if (take(mk(false, "d") ?: R(9, "f5")) == 9) { println("own_arg") }
    val sum = read(mk(false, "e") ?: R(9, "f6")) + 1
    println("sum:${sum}")
    if (strLen(findStr(false) ?: "abc") == 3) { println("str_len") }
    when (read(mk(false, "g") ?: R(9, "f7"))) {
        9 -> println("when_nine")
        else -> println("when_other")
    }
}
"#,
        b"drop:f1\neq_lhs\ndrop:f2\neq_rhs\ndrop:f3\ncond_call\ndrop:p4\nprefix_not\ndrop:f5\nown_arg\ndrop:f6\nsum:10\nstr_len\ndrop:f7\nwhen_nine\n",
    );
}

/// SPEC-1335 G3：Elvis 表达式作为泛型调用实参与命名/重排调用实参（含求值顺序与 `deinit` 验证）。
#[test]
fn elvis_call_argument_in_generic_and_named_calls() {
    assert_both_native_entries(
        r#"
class R(val x: Int, val tag: String) {
    deinit() { println("drop:" + this.tag) }
}

fun mk(flag: Boolean, own t: String): R? {
    println("mk:" + t)
    return if (flag) R(1, t) else null
}

fun fb(x: Int, own t: String): R {
    println("fb:" + t)
    return R(x, t)
}

fun logInt(label: String, v: Int): Int {
    println("int:" + label)
    return v
}

fun <T> id(own x: T): T = x
fun <T> second(a: T, b: Int): Int = b
fun readPair(a: Int, r: R): Int = a + r.x
fun takePair(r: R, own b: R): Int = r.x + b.x

fun main(): Unit {
    val g1 = id(mk(false, "g1") ?: fb(9, "f1"))
    println("g1:${g1.x}")

    val g2 = id<R>(mk(true, "g2") ?: fb(9, "f2"))
    println("g2:${g2.x}")

    val g3 = second(mk(false, "g3") ?: fb(4, "f3"), 7)
    println("g3:${g3}")

    val n1 = readPair(a = 1, r = mk(false, "n1") ?: fb(9, "f4"))
    println("n1:${n1}")

    val n2 = readPair(r = mk(false, "n2") ?: fb(8, "f5"), a = logInt("after_elvis", 2))
    println("n2:${n2}")

    val n3 = takePair(b = mk(false, "n3") ?: fb(6, "f6"), r = mk(true, "r3") ?: fb(0, "f7"))
    println("n3:${n3}")
}
"#,
        b"mk:g1\nfb:f1\ng1:9\nmk:g2\ng2:1\nmk:g3\nfb:f3\ndrop:f3\ng3:7\nmk:n1\nfb:f4\ndrop:f4\nn1:10\nmk:n2\nfb:f5\nint:after_elvis\ndrop:f5\nn2:10\nmk:n3\nfb:f6\nmk:r3\ndrop:f6\ndrop:r3\nn3:7\ndrop:g2\ndrop:f1\n",
    );
}

/// SPEC-1335 G3：字符串 `+` 拼接右侧（左侧为字面量/名称/字符串）的调用实参与直接 Elvis（含 `deinit` 验证）。
#[test]
fn elvis_call_argument_in_string_concat_rhs() {
    assert_both_native_entries(
        r#"
class R(val x: Int, val tag: String) {
    deinit() { println("drop:" + this.tag) }
}

fun mk(flag: Boolean, own t: String): R? = if (flag) R(1, t) else null
fun showR(r: R): String = "r${r.x}"
fun findStr(flag: Boolean): String? = if (flag) "hi" else null

fun main(): Unit {
    val prefix = "p="
    println("a=" + showR(mk(false, "a") ?: R(9, "f1")))
    println(prefix + showR(mk(true, "p1") ?: R(9, "f2")))
    println("s=" + (findStr(false) ?: "none"))
    println("l=" + (showR(mk(false, "b") ?: R(4, "f3"))))
}
"#,
        b"drop:f1\na=r9\ndrop:p1\np=r1\ns=none\ndrop:f3\nl=r4\n",
    );
}
