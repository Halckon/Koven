//! SPEC-1399：Elvis 左侧直接接调用与可空元素；Elvis 作构造实参、容器写入的值与字段赋值。
use super::{assert_both_native_entries, equality_capability::check};

const PRELUDE: &str = r#"import koven.concurrent.*
import koven.text.*
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Limit(val max: Int) {
    fun num(k: Int): Int? = if (k > this.max) null else k
    fun text(k: Int): String? = if (k > this.max) null else "t${k}"
    fun all(key: String): List<Int>? { if (key == "a") { return listOf(8, 9) }
        return null }
}
fun note(s: String): Int { println("note ${s}")
    return 7 }
fun alt(s: String): String { println("alt ${s}")
    return "<${s}>" }
fun find(xs: List<Int>, k: Int): Int? { for (x in xs) { if (x == k) { return x } }
    return null }
fun toInt(s: String): Int? = if (s == "5") 5 else null
fun name(k: Int): String? = if (k == 0) null else "s${k}"
fun res(k: Int): Res? = if (k == 0) null else Res(k)
fun eat(own r: Res, k: Int): String? = if (k == 0) null else "r${r.id}"
fun boom(own r: Res, own s: String): Int? { println("boom ${s} ${r.id}")
    return null }
"#;

fn assert_program(body: &str, stdout: &[u8]) {
    assert_both_native_entries(&format!("{PRELUDE}{body}"), stdout);
}

/// 左侧的临时实参在调用返回时释放一次；右侧只在为空时求值。
#[test]
fn call_results_with_heap_arguments_fall_back() {
    assert_program(
        r#"fun main(): Unit {
    val xs = listOf(1, 2, 3)
    println("${find(xs, 2) ?: 0} ${find(xs, 9) ?: -1} ${find(listOf(4, 5), 5) ?: note("no")}")
    val s = "5"
    val hit = toInt("${s}") ?: note("no")
    val miss = toInt(s + "1") ?: note("miss")
    println("${hit} ${miss}")
    val a = eat(Res(1), 1) ?: "none"
    val b = eat(Res(2), 0) ?: alt("none")
    println("${a} ${b}")
    val c = boom(Res(3), "q" + "r") ?: note("rhs")
    println("${c}")
    println("${toInt("a" + "b") ?: toInt("5" + "") ?: 1} ${toInt("a" + "b") ?: find(xs, 3) ?: 1}")
    println("end")
}
"#,
        b"2 -1 5\nnote miss\n5 7\ndrop 1\ndrop 2\nalt none\nr1 <none>\nboom qr 3\ndrop 3\nnote rhs\n7\n5 3\nend\n",
    );
}

/// 方法、`Map.remove`、`checkedPlus`、通道接收与可空元素，走与普通调用相同的汇合。
#[test]
fn methods_removals_and_elements_fall_back() {
    assert_program(
        r#"fun main(): Unit {
    val b = Limit(3)
    println("${b.num(2) ?: 0} ${b.num(9) ?: note("num")} ${Limit(1).num(5) ?: 3}")
    println(b.text(1) ?: "d")
    println(b.text(8) ?: alt("d"))
    println(b.text(9) ?: name(0) ?: "z")
    for (x in b.all("b" + "c") ?: listOf(5)) { println("${x}") }
    var m = mutableMapOf("a" to "x")
    println(m.remove("a") ?: "gone")
    println(m.remove("a") ?: "gone")
    var r = mutableMapOf("k" to Res(1))
    val first = r.remove("k") ?: Res(2)
    val second = r.remove("k") ?: Res(3)
    println("${first.id} ${second.id}")
    val s = "x"
    println(s.checkedPlus("z") ?: "big")
    val (sender, receiver) = channel<String>()
    if (!sender.send("sent".clone())) { return }
    println(receiver.receive() ?: "eof")
    val none: Int? = null
    val xs = listOf<Int?>(1, none)
    println("${xs[0] ?: note("no")} ${xs[1] ?: note("elem")}")
    println("end")
}
"#,
        b"note num\n2 7 3\nt1\nalt d\n<d>\nz\n5\nx\ngone\n1 3\nxz\nsent\nnote elem\n1 7\nend\ndrop 3\ndrop 1\n",
    );
}

/// 右侧提前离开时，左侧的实参与空结果已清理，外层局部仍按作用域析构。
#[test]
fn leaving_fallbacks_run_after_the_left_side_is_released() {
    assert_program(
        r#"fun f(k: Int): Int {
    val r = Res(1)
    val a = eat(Res(2), k) ?: return note("text")
    println(a)
    val b = find(listOf(4, 5), k + 3) ?: return note("number")
    return b + r.id
}
fun g(k: Int): Unit {
    for (i in 0..2) {
        val a = eat(Res(10 + i), i - k) ?: continue
        println(a)
    }
    println("g")
}
fun main(): Unit {
    println("${f(0)}")
    println("${f(9)}")
    println("${f(1)}")
    g(1)
}
"#,
        b"drop 2\nnote text\ndrop 1\n7\ndrop 2\nr2\nnote number\ndrop 1\n7\ndrop 2\nr2\ndrop 1\n5\ndrop 10\nr10\ndrop 11\ndrop 12\nr12\ng\n",
    );
}

/// 构造实参、容器写入与字段赋值按源码顺序求值；先求值的资源在汇合两侧都保留，旧值析构一次。
#[test]
fn joined_values_are_stored_in_order() {
    assert_program(
        r#"class Pair(val a: Res, var text: String, var b: Res) {}
fun build(k: Int): Int {
    val p = Pair(Res(5), name(k) ?: return note("leave"), Res(6))
    println(p.text)
    return p.a.id
}
fun main(): Unit {
    val p = Pair(Res(1), name(0) ?: alt("x"), res(0) ?: Res(note("made")))
    println("${p.a.id} ${p.text} ${p.b.id}")
    var q = Pair(Res(20), "q", Res(21))
    q.text = name(0) ?: "none"
    q.b = res(0) ?: Res(22)
    println(q.text)
    q.text = name(4) ?: alt("no")
    println(q.text)
    println("${build(0)}")
    println("${build(3)}")
    var xs = mutableListOf<Res>()
    val n: Res? = null
    xs.add(n ?: Res(30))
    xs.add(res(31) ?: Res(note("no")))
    var m = mutableMapOf<String, String>()
    m.put("a" + "b", name(0) ?: "d")
    println("${xs.size} ${m.size}")
    println("end")
}
"#,
        b"alt x\nnote made\n1 <x> 7\ndrop 21\nnone\ns4\nnote leave\ndrop 5\n7\ns3\ndrop 6\ndrop 5\n5\n2 1\nend\ndrop 31\ndrop 30\ndrop 22\ndrop 20\ndrop 7\ndrop 1\n",
    );
}

/// 下标与键先于右侧求值，写入时旧元素析构一次；具名接收者的借用跨越两条边。
#[test]
fn indexed_writes_and_method_arguments_accept_joined_values() {
    assert_program(
        r#"class Show(val k: Int) {
    fun show(s: String, r: Res): Unit { println("${this.k}:${s}:${r.id}") }
    fun go(k: Int): Unit { this.show(name(k) ?: "go", res(k) ?: Res(40)) }
}
class Text(var s: String) {
    inout fun set(k: Int): Unit { this.s = name(k) ?: "def" }
}
value class Tag(val s: String, val n: Int)
fun tag(k: Int): Tag? = if (k == 0) null else Tag("tag", k)
fun main(): Unit {
    var m = mutableMapOf<String, Res>()
    m["a" + "b"] = res(0) ?: Res(1)
    m["ab"] = res(2) ?: Res(note("no"))
    m[alt("c")] = res(0) ?: Res(note("value"))
    var xs = mutableListOf(Res(10), Res(11))
    xs[note("index") - 7] = res(0) ?: Res(12)
    println("${m.size} ${xs[0].id}")
    val w = Show(3)
    w.show(name(0) ?: "x", res(0) ?: Res(20))
    w.go(0)
    w.go(6)
    var t = Text("a")
    t.set(0)
    println(t.s)
    t.set(5)
    println(t.s)
    var tags = mutableListOf<Tag>()
    tags.add(tag(0) ?: Tag(name(2) ?: "q", 1))
    println("${tags[0].s} ${tags[0].n}")
    println("end")
}
"#,
        b"drop 1\nalt c\nnote value\nnote index\ndrop 10\n2 12\n3:x:20\ndrop 20\n3:go:40\ndrop 40\n3:s6:6\ndrop 6\ndef\ns5\ns2 1\nend\ndrop 11\ndrop 12\ndrop 7\ndrop 2\n",
    );
}

/// 带主体的 `when` 分支里：主体为标量、可空局部、枚举载荷与字段；分支可不写花括号。
#[test]
fn joined_values_work_inside_when_entries_with_a_subject() {
    assert_program(
        r#"class Slot(var r: Res?)
enum class Ev { Own(r: Res), Text(s: String), Empty }
fun ev(k: Int): Ev = when (k) { 0 -> Ev.Own(Res(50))
    1 -> Ev.Text("t")
    else -> Ev.Empty }
fun scalar(k: Int): Unit { val h = Slot(Res(1))
    when (k) {
        0 -> { val x = res(0) ?: Res(9)
            println("${x.id}") }
        1 -> h.r = res(0) ?: Res(10)
        2 -> println(name(0) ?: "x")
        else -> { val x = res(k) ?: return
            println("${x.id}") }
    }
    println("end ${k}") }
fun nullable(k: Int): Unit { val u = res(k)
    when (u) { null -> { val x = res(0) ?: Res(20)
            println("none ${x.id}") }
        else -> { println(name(0) ?: "some")
            val x = res(21) ?: return
            println("${u.id} ${x.id}") } } }
fun payload(k: Int): Unit { val e = ev(k)
    when (e) { is Ev.Own -> { val x = res(0) ?: Res(30)
            println("${e.r.id} ${x.id}") }
        is Ev.Text -> println(name(0) ?: "y${e.s}")
        is Ev.Empty -> { for (i in 0..1) { val x = res(i) ?: continue
                println("loop ${x.id}") } } } }
fun text(k: Int): String = when (k) { 0 -> name(0) ?: "zero"
    else -> name(k) ?: "no" }
fun plain(k: Int): Unit { if (k == 0) println(name(0) ?: "if") else println(name(k) ?: "no") }
fun main(): Unit {
    for (k in 0..3) { scalar(k) }
    nullable(0)
    nullable(22)
    for (k in 0..2) { payload(k) }
    println("${text(0)} ${text(3)}")
    plain(0)
    plain(1)
}
"#,
        b"9\ndrop 9\nend 0\ndrop 1\ndrop 1\nend 1\ndrop 10\nx\nend 2\ndrop 1\n3\ndrop 3\nend 3\ndrop 1\nnone 20\ndrop 20\nsome\n22 21\ndrop 21\ndrop 22\n50 30\ndrop 30\ndrop 50\nyt\nloop 1\ndrop 1\nzero s3\nif\ns1\n",
    );
}

/// 同一调用的其他 `&` 实参跨越两条边保持独占；右侧提前离开时先结束它。
#[test]
fn an_exclusive_argument_stays_lent_across_the_join() {
    assert_program(
        r#"class Shelf(var xs: MutableList<Res>) {
    inout fun fill(k: Int): Unit { put(&this.xs, res(k) ?: Res(60)) }
}
fun put(inout xs: MutableList<Res>, own r: Res): Unit { println("put ${r.id}")
    xs.add(r) }
fun late(own r: Res, inout n: Int): Unit { n = n + r.id }
fun early(k: Int): Unit { var xs = mutableListOf(Res(70))
    put(&xs, res(k) ?: return)
    println("${xs.size}") }
fun main(): Unit {
    var xs = mutableListOf<Res>()
    put(&xs, res(0) ?: Res(2))
    put(&xs, res(3) ?: Res(4))
    var n = 1
    late(res(0) ?: Res(5), &n)
    println("${xs.size} ${n}")
    val shelf = Shelf(mutableListOf())
    shelf.fill(0)
    println("${shelf.xs.size}")
    early(0)
    early(71)
}
"#,
        b"put 2\nput 3\ndrop 5\n2 6\nput 60\n1\ndrop 70\nput 71\n2\ndrop 71\ndrop 70\ndrop 60\ndrop 3\ndrop 2\n",
    );
}

/// `&xs` 的借用在后续实参求值前已建立，两侧操作数再用 `xs` 都是冲突。
#[test]
fn operands_cannot_reuse_the_exclusively_lent_place() {
    for operand in [
        "xs.removeLastOrNull() ?: Res(1)",
        "last(xs) ?: Res(1)",
        "res(0) ?: Res(xs.size)",
        "res(0) ?: last(xs) ?: Res(1)",
    ] {
        let (code, stderr) = check(&format!(
            "class Res(val id: Int)\nfun res(k: Int): Res? = if (k == 0) null else Res(k)\nfun last(xs: MutableList<Res>): Res? = res(xs.size)\nfun put(inout xs: MutableList<Res>, own r: Res): Unit {{ xs.add(r) }}\nfun main(): Unit {{ var xs = mutableListOf(Res(1))\n    put(&xs, {operand}) }}\n"
        ));
        assert_eq!(code, Some(1), "{operand}: {stderr}");
        assert!(stderr.contains("L0135"), "{operand}: {stderr}");
    }
}
