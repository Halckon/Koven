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

/// `for` 直接遍历就地构造的可空元素容器，含提前返回、外层 `while` 与外层非空临时容器。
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
fun nested(): Unit {
    for (a in listOf(1, 2)) {
        for (x in listOf<Int?>(null, a)) { println("n${a} ${x == null}") }
    }
}
fun nestedText(): Unit {
    for (a in listOf("p" + "q")) {
        println(a)
        for (x in listOf<Tag?>(null, Tag("r" + "s"))) { tag(x) }
    }
}
fun main(): Unit {
    for (x in listOf<String?>("a" + "b", null)) { text(x) }
    for (x in mutableListOf<Tag?>(Tag("t" + "g"), null)) { tag(x) }
    early(true)
    early(false)
    loops()
    nested()
    nestedText()
}
"#,
    b"false\ntrue\nfalse\ntrue\ntrue\ntrue\nfalse\nend\nwfalse\nwtrue\nwfalse\nwtrue\n\
n1 true\nn1 false\nn2 true\nn2 false\npq\ntrue\nfalse\n",
);

/// `&xs[i]` 作 `inout` 实参：自有与 `inout` 容器、标量与 MoveOnly 元素、多个实参、有返回值的调用。
const ELEMENT_INOUT_ARGUMENT: Program = (
    "element_inout",
    r#"
class Tag(val name: String)
class Adder(val step: Int) { fun grow(inout a: Int): Unit { a = a + this.step } }
fun show(t: Tag): Unit { println(t.name) }
fun set(inout a: Int): Unit { a = a + 70 }
fun text(inout a: String, own v: String): Unit { a = v }
fun tag(inout a: Tag): Unit { a = Tag("n" + "ew") }
fun list(inout a: List<Int>): Int { a = listOf(7, 8, 9)
return a.size }
fun add(k: Int, inout a: Int, n: Int): Int { a = a + k * n
return a }
fun swap2(inout a: String, inout b: String): Unit { swap(&a, &b) }
fun forward(inout l: MutableList<String>, i: Int): Unit { text(&l[i], "f" + "w") }
fun next(inout i: Int): Int { i = i + 1
return i }
fun main(): Unit {
    var l = arrayOf(1, 2)
    set(&l[1])
    println("${l[0]} ${l[1]}")
    println("${add(3, &l[0], 4)}")
    var m = mutableListOf("a" + "1", "b" + "2")
    text(&m[1], "s" + "t")
    forward(&m, 0)
    swap2(&m[0], &m[1])
    println(m[0] + " " + m[1])
    var t = arrayOf(Tag("o" + "ld"))
    tag(&t[0])
    show(t[0])
    var n = mutableListOf(listOf(1))
    println("${list(&n[0])}")
    val adder = Adder(5)
    adder.grow(&l[0])
    println("${l[0]}")
    var i = 0
    var k = mutableListOf(0, 0, 0)
    set(&k[next(&i)])
    println("${k[0]} ${k[1]} ${i}")
}
"#,
    b"1 72\n13\nst fw\nnew\n3\n18\n0 70 1\n",
);

/// 资源元素经 `&xs[i]` 替换：旧值与容器剩余元素各析构一次，后续实参提前返回时也不重复。
const ELEMENT_INOUT_DROP: Program = (
    "element_inout_drop",
    r#"
class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun put(inout a: D, own v: D): Unit { a = v }
fun look(inout a: D, k: Int): Int { return a.n + k }
fun early(c: Boolean): Unit {
    var l = mutableListOf(D(7))
    println("${look(&l[0], if (c) { return } else 3)}")
}
fun main(): Unit {
    var l = mutableListOf(D(1), D(2))
    println("${look(&l[1], 3)}")
    put(&l[0], D(5))
    println("end")
    early(true)
    early(false)
}
"#,
    b"5\ndrop 1\nend\ndrop 7\n10\ndrop 7\ndrop 2\ndrop 5\n",
);

/// `xss[i][j]` 与 `xss[i].size` 只借用外层元素，下标可提前退出。
const NESTED_ELEMENT_READ: Program = (
    "element_nested",
    r#"
class Box2(val rows: List<List<Int>>)
fun cell(b: List<List<Int>>, i: Int, j: Int): Int { return b[i][j] }
fun inout_cell(inout b: MutableList<MutableList<Int>>): Int { return b[0][0] + b[0].size }
fun pick(l: List<List<Int>>, c: Boolean): Int { return l[0][if (c) { return 40 } else 0] }
fun shared(n: Int): Int = n * 2
fun pick_shared(l: List<List<Int>>, c: Boolean): Int { return shared(l[1][if (c) { return 70 } else 0]) }
fun main(): Unit {
    val l = listOf(listOf(1), listOf(2, 3))
    println("${l[1][1]} ${l[1].size} ${cell(l, 1, 0)}")
    val d = listOf(listOf(listOf(4), listOf(5, 6)))
    println("${d[0][1][1]} ${d[0][1].size} ${d[0].size}")
    val b = Box2(listOf(listOf(8, 9)))
    println("${b.rows[0][1]} ${b.rows[0].size}")
    var m = mutableListOf(mutableListOf(3, 4))
    println("${inout_cell(&m)}")
    println("${pick(l, true)} ${pick(l, false)}")
    println("${shared(l[1][1])} ${shared(d[0][1][0])} ${pick_shared(l, true)} ${pick_shared(l, false)}")
    var i = 0
    while (i < l[1].size) { println("${l[1][i]}")
i = i + 1 }
}
"#,
    b"3 2 2\n6 2 2\n9 2\n5\n40 1\n6 10 70 4\n2\n3\n",
);

/// `f(xss[i][j])` 把 MoveOnly 的内层元素借给被调方，元素仍由最外层容器析构一次。
const NESTED_ELEMENT_ARGUMENT: Program = (
    "element_nested_argument",
    r#"
class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun show(d: D): Unit { println("show ${d.n}") }
fun both(a: D, b: D): Int { return a.n * 10 + b.n }
fun text(l: List<List<String>>, i: Int): Unit { println(l[i][i + 1]) }
fun deep(l: List<List<List<D>>>): Unit { show(l[0][1][0]) }
fun main(): Unit {
    val l = listOf(listOf(D(1)), listOf(D(2), D(3)))
    show(l[1][1])
    println("${both(l[0][0], l[1][0])}")
    text(listOf(listOf("a" + "b", "c" + "d")), 0)
    deep(listOf(listOf(listOf(D(4)), listOf(D(5)))))
    println("end")
}
"#,
    b"show 3\n12\ncd\nshow 5\ndrop 5\ndrop 4\nend\ndrop 3\ndrop 2\ndrop 1\n",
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

#[test]
fn element_place_is_an_inout_argument() {
    assert_both_native_entries(ELEMENT_INOUT_ARGUMENT.1, ELEMENT_INOUT_ARGUMENT.2);
}

#[test]
fn element_inout_argument_drops_each_owner_once() {
    assert_both_native_entries(ELEMENT_INOUT_DROP.1, ELEMENT_INOUT_DROP.2);
}

#[test]
fn nested_element_reads_borrow_the_outer_element() {
    assert_both_native_entries(NESTED_ELEMENT_READ.1, NESTED_ELEMENT_READ.2);
}

#[test]
fn nested_move_only_elements_are_shared_arguments() {
    assert_both_native_entries(NESTED_ELEMENT_ARGUMENT.1, NESTED_ELEMENT_ARGUMENT.2);
}

#[cfg(target_os = "macos")]
#[test]
fn build_parity_programs_report_zero_leaks() {
    let programs = [
        ELVIS_MAP_RESULT,
        MOVE_ENUM_CASE_VALUE,
        CONST_UNIT_ELVIS,
        TEMPORARY_NULLABLE_FOR,
        ELEMENT_INOUT_ARGUMENT,
        ELEMENT_INOUT_DROP,
        NESTED_ELEMENT_READ,
        NESTED_ELEMENT_ARGUMENT,
    ];
    let failures = super::macos_leaks::check_programs("", &programs, &[]);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
