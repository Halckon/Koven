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

/// SPEC-1190 (N03)：Elvis 左侧直接调用支持向可空 Copyable 标量形参传入同型可空、非空内层与 `null` 实参。
#[test]
fn elvis_direct_call_accepts_nullable_copyable_scalar_arguments() {
    assert_both_native_entries(
        r#"
fun idInt(x: Int?): Int? = x
fun idLong(x: Long?): Long? = x
fun idChar(x: Char?): Char? = x
fun idBool(x: Boolean?): Boolean? = x
fun main() {
    val a: Int? = 7
    val b: Int? = null
    println("${idInt(3) ?: -1} ${idInt(null) ?: -1} ${idInt(a) ?: -1} ${idInt(b) ?: -1}")
    println("${idLong(42L) ?: -1L} ${idLong(null) ?: -1L}")
    println("${idChar('k') ?: 'z'} ${idChar(null) ?: 'z'}")
    println("${idBool(true) ?: false} ${idBool(null) ?: false}")
}
"#,
        b"3 -1 7 -1\n42 -1\nk z\ntrue false\n",
    );
}

/// SPEC-1191 (N03)：Copyable 标量 `?.toString()` 在可空与非空 receiver、Elvis 与可空局部路径上均可正确 lowering。
#[test]
fn safe_scalar_to_string_lowers_nullable_and_non_null_receivers() {
    assert_both_native_entries(
        r#"
fun intStr(x: Int?): String = x?.toString() ?: "none"
fun intOpt(x: Int?): String? = x?.toString()
fun intLocal(x: Int?): String {
    val s = x?.toString()
    return s ?: "n"
}
fun longStr(x: Long?): String = x?.toString() ?: "none"
fun boolStr(b: Boolean?): String = b?.toString() ?: "none"
fun charStr(c: Char?): String = c?.toString() ?: "none"
fun nonNullInt(x: Int): String = x?.toString() ?: "none"
fun main() {
    println("${intStr(3)} ${intStr(null)}")
    val o1 = intOpt(7) ?: "x"
    val o2 = intOpt(null) ?: "x"
    println("${o1} ${o2}")
    println("${intLocal(9)} ${intLocal(null)}")
    println("${longStr(42L)} ${longStr(null)}")
    println("${boolStr(true)} ${boolStr(false)} ${boolStr(null)}")
    println("${charStr('k')} ${charStr(null)}")
    println(nonNullInt(5))
}
"#,
        b"3 none\n7 x\n9 n\n42 none\ntrue false none\nk none\n5\n",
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

/// SPEC-1193 (N03)：字符串插值操作数内直接写 owned `String` Elvis（`"${intOpt(7) ?: "x"}"`）。
#[test]
fn interpolation_operand_accepts_owned_string_elvis() {
    assert_both_native_entries(
        r#"
fun intOpt(v: Int): String? {
    if (v > 0) { return "pos" }
    return null
}
fun main() {
    println("${intOpt(7) ?: "x"}")
    println("v=${intOpt(0) ?: "x"}!")
    val msg = "r=${intOpt(3) ?: "z"}"
    println(msg)
}
"#,
        b"pos\nv=x!\nr=pos\n",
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
