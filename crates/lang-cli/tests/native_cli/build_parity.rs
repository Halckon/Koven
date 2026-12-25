//! SPEC-1335：`check` 通过的程序在 `build` 中不得以内部错误失败。每个程序走单文件与项目两个入口，
//! 断言输出；macOS 另以 `leaks` 核对堆值恰好释放（重复释放会使程序异常退出）。
use super::assert_both_native_entries;

type Program = (&'static str, &'static str, &'static [u8]);

/// 同程序另有同型 Map 移除时，可空值改用 MapResult 表示；`return` / `continue` / `break`
/// 三种早退仍须识别它，空值边只退役空包装。
const ELVIS_MAP_RESULT: Program = (
    "elvis_map",
    r#"
class Tag(val name: String)
fun list(c: Boolean): List<Int>? = if (c) listOf(1, 2) else null
fun text(c: Boolean): String? = if (c) "te" + "xt" else null
fun tag(c: Boolean): Tag? = if (c) Tag("t" + "ag") else null
fun viaReturn(c: Boolean): Unit {
    val kept = "k" + "ept"
    val r = list(c) ?: return
    println("${r.size} " + kept)
}
fun viaText(c: Boolean): Int {
    val r = text(c) ?: return 0
    println(r)
    return 1
}
fun viaTag(c: Boolean): Unit {
    val r = tag(c) ?: return
    println(r.name)
}
fun viaLoops(): Unit {
    for (i in 0..<3) {
        val r = list(i != 1) ?: continue
        println("c${i} ${r[1]}")
    }
    for (i in 0..<3) {
        val r = list(i == 0) ?: break
        println("b${i} ${r[0]}")
    }
}
fun size(l: List<Int>): Unit { println("${l[0]}") }
fun lookups(): Unit {
    var a = mutableMapOf<Int, List<Int>>()
    a.put(1, listOf(5))
    val x = a.remove(1)
    if (x != null) { size(x) }
    var b = mutableMapOf<Int, String>()
    b.put(1, "s" + "v")
    println("${b.remove(2) == null}")
    var c = mutableMapOf<Int, Tag>()
    c.put(1, Tag("m" + "t"))
    val z = c.remove(1)
    if (z != null) { println(z.name) }
}
fun main(): Unit {
    viaReturn(true)
    viaReturn(false)
    println("${viaText(true) + viaText(false)}")
    viaTag(true)
    viaTag(false)
    viaLoops()
    lookups()
}
"#,
    b"2 kept\ntext\n1\ntag\nc0 2\nc2 2\nb0 1\n5\ntrue\nmt\n",
);

/// MoveOnly enum 的 `when` 以值形式写无载荷 case：自有局部、Borrow 形参、临时主体与提前释放的
/// 主体都只比较判别值，与 `is` 形式、`else` 混用时结果一致。
const MOVE_ENUM_CASE_VALUE: Program = (
    "enum_case",
    r#"
enum class E { A, B, C(s: String) }
fun borrowed(e: E): Int { return when (e) { E.A -> 1
E.B -> 2
is E.C -> 3 } }
fun owned(own e: E): String { return when (e) { is E.A -> "a"
E.B -> "b"
else -> "else" } }
fun named(e: E): Unit { when (e) { E.A, E.B -> println("bare")
is E.C -> println("c " + e.s) } }
fun make(k: Int): E = if (k == 0) E.A else if (k == 1) E.B else E.C("p" + "ay")
fun main(): Unit {
    for (k in 0..<3) {
        val e = make(k)
        when (e) { E.B -> println("b")
is E.C -> println("c")
E.A -> println("a") }
        println("${borrowed(e)}")
        named(e)
        println(owned(e))
        println(when (make(k)) { E.A -> "ta"
else -> "te" })
        val last = make(k)
        println(when (last) { E.B -> "lb"
is E.A -> "la"
is E.C -> "lc" })
    }
}
"#,
    b"a\n1\nbare\na\nta\nla\nb\n2\nbare\nb\nte\nlb\nc\n3\nc pay\nelse\nte\nlc\n",
);

/// 含 `const val` 的编译单元走常量路由；临时可空值的 Elvis 与普通路由一致，回退可以是常量本身。
const CONST_UNIT_ELVIS: Program = (
    "const_elvis",
    r#"
const val LIMIT: Int = 7
const val NAME: String = "fallback"
class R(val n: Int)
fun mk(c: Boolean): R? = if (c) R(5) else null
fun text(c: Boolean): String? = if (c) "te" + "xt" else null
fun early(c: Boolean): Int {
    val r = mk(c) ?: return LIMIT
    return r.n
}
fun main(): Unit {
    val a = mk(false) ?: R(LIMIT)
    val b = mk(true) ?: R(1)
    println("${a.n} ${b.n}")
    println(text(false) ?: NAME)
    println(text(true) ?: NAME)
    println("${early(true)} ${early(false)}")
    for (i in 0..<3) {
        val t = text(i != 1) ?: continue
        println("${i} " + t)
    }
}
"#,
    b"7 5\nfallback\ntext\n5 7\n0 text\n2 text\n",
);

/// `for` 直接遍历就地构造的可空元素容器，含提前返回与外层 `while`。
const TEMPORARY_NULLABLE_FOR: Program = (
    "for_nullable",
    r#"
class Tag(val name: String)
fun text(s: String?): Unit { println("${s == null}") }
fun tag(t: Tag?): Unit { println("${t == null}") }
fun num(k: Int): Int? = if (k == 0) null else k
fun early(c: Boolean): Unit {
    for (x in listOf(num(0), num(2))) {
        println("${x == null}")
        if (c) { return }
    }
    println("end")
}
fun loops(): Unit {
    var i = 0
    while (i < 2) {
        for (x in arrayOf<Int?>(null, i)) { println("w${x != null}") }
        i = i + 1
    }
}
fun main(): Unit {
    for (x in listOf<String?>("a" + "b", null)) { text(x) }
    for (x in mutableListOf<Tag?>(Tag("t" + "g"), null)) { tag(x) }
    early(true)
    early(false)
    loops()
}
"#,
    b"false\ntrue\nfalse\ntrue\ntrue\ntrue\nfalse\nend\nwfalse\nwtrue\nwfalse\nwtrue\n",
);

#[test]
fn diverging_elvis_accepts_map_result_representation() {
    assert_both_native_entries(ELVIS_MAP_RESULT.1, ELVIS_MAP_RESULT.2);
}

#[test]
fn move_only_enum_when_accepts_payloadless_case_values() {
    assert_both_native_entries(MOVE_ENUM_CASE_VALUE.1, MOVE_ENUM_CASE_VALUE.2);
}

#[test]
fn const_unit_lowers_owned_elvis() {
    assert_both_native_entries(CONST_UNIT_ELVIS.1, CONST_UNIT_ELVIS.2);
}

#[test]
fn for_iterates_temporary_nullable_container() {
    assert_both_native_entries(TEMPORARY_NULLABLE_FOR.1, TEMPORARY_NULLABLE_FOR.2);
}

#[cfg(target_os = "macos")]
#[test]
fn build_parity_programs_report_zero_leaks() {
    let programs = [ELVIS_MAP_RESULT, MOVE_ENUM_CASE_VALUE, CONST_UNIT_ELVIS, TEMPORARY_NULLABLE_FOR];
    let failures = super::macos_leaks::check_programs("", &programs, &[]);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
