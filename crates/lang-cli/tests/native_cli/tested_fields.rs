//! SPEC-1393（Guide 06）：字段与枚举载荷作判空、`is` 的操作数和 `when` 主体。
//! 判定只读标记或借用文本，字段仍归原所有者，全程恰好析构一次。
use super::{TestDirectory, assert_both_native_entries};
use std::{fs, process::Command};

/// 对象字段判空：`this`、形参、分组、`while` 条件与临时父对象；判定不移动字段。
#[test]
fn nullable_fields_are_compared_without_moving_them() {
    assert_both_native_entries(
        r#"
class Node(val v: Int, var next: Node?) { deinit() { println("~${this.v}") } }
class Tree(val l: Tree?, val r: Tree?) {
    fun leaf(): Boolean = this.l == null && r == null
    fun kids(): Int { var c = 0; if (this.l != null) { c = c + 1 }; if (null != r) { c = c + 1 }; return c }
}
fun tail(borrow n: Node): Boolean = (n.next) == null
fun shape(borrow t: Tree): String = when (t.l) { null -> "no-left"; else -> "left" }
fun mk(): Node = Node(9, Node(8, null))
fun main(): Unit {
    val n = Node(1, Node(2, null))
    println("${n.next == null} ${tail(n)}")
    val t = Tree(Tree(null, null), null)
    println("${t.leaf()} ${t.kids()} ${shape(t)}")
    println("${mk().next == null}")
    while (n.next != null) { n.next = null }
    println("${n.next == null} ${tail(n)}")
    println("end")
}
"#,
        b"false false\nfalse 1 left\n~9\n~8\nfalse\n~2\ntrue true\nend\n~1\n",
    );
}

/// 只看空标记的主体不依赖源码里另有 `Boolean` 或 `Int`；分支里字段仍是可空类型。
#[test]
fn presence_only_subjects_need_no_other_scalar_types() {
    assert_both_native_entries(
        r#"
class Node {}
class Holder(val item: Node?, val text: String?)
class Cell<T>(val item: T?)
fun read(x: Node?): Unit {}
fun probe(h: Holder): Unit = when (h.item) { null -> println("null"); else -> { read(h.item); println("node") } }
fun text(h: Holder): Unit { when ((h.text)) { null -> println("none"); else -> println("text") } }
fun cell(c: Cell<Node>): Unit { when (c.item) { null -> println("empty"); else -> println("full") } }
fun main(): Unit {
    probe(Holder(null, "t")); probe(Holder(Node(), null))
    text(Holder(null, "t")); text(Holder(Node(), null))
    cell(Cell(Node()))
}
"#,
        b"null\nnode\ntext\nnone\nfull\n",
    );
}

/// 带 String 或资源载荷的枚举字段，含可空枚举：空值不与任何 case 相等，`!is C` 对它成立。
/// 主体只求值一次，标记读出后借用即归还，所以分支可以改写字段，旧值恰好析构一次。
#[test]
fn enum_fields_select_by_case_and_drop_once() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ex { Num(s: String), Own(r: R), Add }
class T(var e: Ex, var o: Ex?) {
    fun k(): Int = when (this.e) { is Ex.Num -> 1; is Ex.Own -> 2; is Ex.Add -> 3 }
    fun j(): Int = when (o) { null -> 0; is Ex.Num, is Ex.Own -> 1; else -> 2 }
}
fun mk(): T = T(Ex.Own(R(7)), Ex.Num("q"))
fun main(): Unit {
    val t = T(Ex.Num("a"), null)
    println("${t.k()} ${t.j()} ${t.e is Ex.Num} ${t.o !is Ex.Num} ${t.o is Ex.Add}")
    for (i in 0..2) {
        when (t.e) { is Ex.Num -> { t.e = Ex.Own(R(5)) }; is Ex.Own -> { t.e = Ex.Add }; else -> println("stop") }
        println("${t.k()}")
    }
    t.o = Ex.Own(R(6))
    println("${t.j()} ${t.o is Ex.Own} ${t.o == null}")
    when (t.o) { null -> println("null"); is Ex.Own -> { t.o = null; println("cleared") }; else -> println("else") }
    when (t.o) { !is Ex.Num -> println("not num"); else -> println("num") }
    when (mk().e) { is Ex.Own -> println("own"); else -> println("other") }
    println("${mk().e is Ex.Own}")
    println("end")
}
"#,
        b"1 0 true true false\n2\n~5\n3\nstop\n3\n1 true false\n~6\ncleared\nnot num\n~7\nown\n~7\ntrue\nend\n",
    );
}

/// `r.error` 作主体，嵌在外层 `when` 的分支里；语句与值两种位置，活动载荷只析构一次。
#[test]
fn result_payloads_are_when_subjects() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Failure { NotFound(s: String), Held(r: R), Other }
fun f(n: Int): Result<Int, Failure> {
    if (n == 0) { return Ok(n) }
    if (n == 1) { return Err(Failure.NotFound("x${n}")) }
    if (n == 2) { return Err(Failure.Held(R(n))) }
    return Err(Failure.Other)
}
fun kind(borrow r: Result<Int, Failure>): String = when (r) {
    is Ok -> "ok"
    is Err -> when (r.error) { is Failure.NotFound -> "nf"; is Failure.Held -> "held"; is Failure.Other -> "o" }
}
fun main(): Unit {
    for (i in 0..3) {
        val r = f(i)
        println(kind(r))
        when (r) {
            is Ok -> println("ok ${r.success}")
            is Err -> when (r.error) { is Failure.NotFound -> println("nf"); is Failure.Held -> println("h"); else -> println("o") }
        }
    }
    println("end")
}
"#,
        b"ok\nok 0\nnf\nnf\nheld\nh\n~2\no\no\nend\n",
    );
}

/// String 与 `String?` 字段主体的借用跨全部条件，条件提前返回时照常归还；
/// 临时父对象在选中分支之前析构。
#[test]
fn text_fields_are_borrowed_across_every_condition() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
class H(var name: String, var alias: String?, val r: R) {
    fun k(): Int = when (this.name) { "a" -> 1; "b", "c" -> 2; else -> 3 }
    fun q(): Int = when (alias) { null -> 0; "x" -> 1; else -> 2 }
}
fun pick(borrow h: H, w: String): Int = when (h.name) { w -> 1; "${w}!" -> 2; else -> 3 }
fun mk(n: Int): H = H("t${n}", null, R(n))
fun find(h: H, stop: Boolean): Int { when (h.name) { if (stop) { return -1 } else { "zz" } -> return 1; else -> return 2 } }
fun eat(own h: H): Int = h.r.n
fun take(own h: H): Int { when (h.name) { "t6" -> return eat(h); else -> { return h.r.n } } }
fun main(): Unit {
    val h = H("c", null, R(1))
    println("${h.k()} ${h.q()} ${pick(h, "c")} ${pick(h, "d")}")
    when (h.name) { "c" -> { h.name = "b!"; println(h.name) }; else -> println("no") }
    h.alias = "x"
    println("${h.q()} ${pick(h, "b")}")
    when (h.alias) { null -> println("null"); else -> println("some") }
    when (mk(3).name) { "t3" -> println("t3"); else -> println("no") }
    println("${find(mk(4), true)} ${find(mk(5), false)}")
    println("${take(mk(6))} ${take(mk(7))}")
    println("end")
}
"#,
        b"2 0 1 3\nb!\n1 2\nsome\n~3\nt3\n~4\n~5\n-1 2\n~6\n~7\n6 7\nend\n~1\n",
    );
}

/// 多级字段、值类字段、`rc.value.f`、遍历绑定的字段与 `borrow val` 名字走同一套规则。
#[test]
fn nested_places_and_borrowed_names_are_tested_in_place() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ex { Num(s: String), Own(r: R), Add }
value class V(val e: Ex, val s: String, val o: String?, val x: Ex?)
class In(val name: String, val e: Ex, val r: R?, val v: V)
class Out(val i: In, val n: Out?) { fun k(): Int = when (this.i.v.e) { is Ex.Num -> 1; else -> 2 } }
fun one(own e: Ex): In = In("k", e, null, V(Ex.Num("z"), "q", null, Ex.Add))
fun main(): Unit {
    val t = Out(one(Ex.Add), null)
    println("${t.k()} ${t.n == null} ${t.i.v.o == null} ${t.i.e is Ex.Add}")
    when (t.i.v.s) { "x", "q" -> println("Q"); else -> println("E") }
    when (t.i.v.x) { null -> println("null"); is Ex.Add -> println("add"); else -> println("E") }
    val x = Rc(one(Ex.Own(R(1))))
    when (x.value.name) { "k" -> println("k"); else -> println("no") }
    when (x.value.e) { is Ex.Own -> println("own"); else -> println("no") }
    println("${x.value.r == null}")
    for (y in listOf(one(Ex.Add), one(Ex.Own(R(2))))) {
        when (y.e) { is Ex.Own -> println("own"); else -> println("no") }
        when (y.name) { "k" -> println("k"); else -> println("no") }
    }
    borrow val e = t.i.e
    when (e) { is Ex.Num -> println("n ${e.s}"); else -> println("other") }
    borrow val n = t.n
    println("${n == null} ${e is Ex.Add}")
    println("end")
}
"#,
        b"1 true true true\nQ\nadd\nk\nown\ntrue\nno\nk\nown\nk\n~2\nother\ntrue true\nend\n~1\n",
    );
}

/// Copyable 可空字段：只有 `null` / `else` 的主体与 `is` 操作数只读标记，不比较载荷；
/// 覆盖标量、值类、枚举与泛型字段。
#[test]
fn copyable_nullable_fields_are_tested() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class K { X, Y(n: Int), Z }
value class P(val a: Int)
class C(var n: Int?, var b: Boolean?, var d: Double?, var p: P?, var k: K?, val r: R) {
    fun seen(): Int = when (this.n) { null -> 0; else -> 1 }
    fun case(): Boolean = k is K.Y
}
class Cell<T>(var item: T?) { fun full(): Int = when (this.item) { null -> 0; else -> 1 } }
fun <T> full(borrow c: Cell<T>): Int = when (c.item) { null -> 0; else -> 1 }
fun mk(k: K?): C = C(null, true, 1.5, P(1), k, R(7))
fun main(): Unit {
    val c = mk(K.Y(2))
    println("${c.seen()} ${c.case()} ${c.k is K.X} ${c.k !is K.X}")
    when (c.b) { null -> println("null"); else -> println("b") }
    when (c.d) { null -> println("null"); else -> println("d") }
    when (c.p) { null -> println("null"); else -> { c.p = null; println("${c.p == null}") } }
    when (c.k) { null -> println("null"); else -> { c.k = null; println("${c.k is K.Y} ${c.k !is K.Y}") } }
    when (mk(null).n) { null -> println("null"); else -> println("n") }
    println("${mk(K.Z).k is K.Z}")
    println("${full(Cell<Int>(1))} ${full(Cell<K>(null))} ${Cell<Int>(null).full()} ${Cell<String>("s").full()}")
    println("end")
}
"#,
        b"0 true false true\nb\nd\ntrue\nfalse true\n~7\nnull\n~7\ntrue\n1 0 0 1\nend\n~7\n",
    );
}

/// 判定不留下事实：分支里经方法、`inout` 实参、字段赋值或重绑所有者改写后，再判重新读取字段。
#[test]
fn rewritten_fields_are_read_again() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ex { Num(s: String), Own(r: R), Add }
class H(var r: R?, var s: String?, var n: Int?, var e: Ex) {
    inout fun clear(): Boolean { this.r = null; this.s = null; this.n = null; return true }
    inout fun set(own e: Ex): Unit { this.e = e }
    inout fun step(): Int { if (this.r != null) { this.clear(); if (r == null) { return 1 }; return 2 }; return 3 }
}
fun mk(n: Int): H = H(R(n), "s${n}", n, Ex.Own(R(n + 10)))
fun wipeOwner(inout h: H): Unit { h.r = null }
fun wipeField(inout r: R?): Unit { r = null }
fun wipeText(inout s: String?): Unit { s = null }
fun main(): Unit {
    var h = mk(1)
    if (h.r != null && h.clear() && h.r == null) { println("${h.s == null} ${h.n ?: -1}") }
    h.r = R(2); if (h.r != null) { wipeField(&h.r); println("${h.r == null}") }
    h.r = R(3); if (h.r != null) { wipeOwner(&h); println("${h.r == null}") }
    h.r = R(4); println("${h.step()} ${h.step()}")
    h.s = "t${1}"; when (h.s) { null -> println("bad"); "t1" -> { wipeText(&h.s); println("${h.s == null}") }; else -> println("bad") }
    when (h.e) {
        is Ex.Own -> { h.set(Ex.Own(R(5))); when (h.e) { is Ex.Own -> { h.set(Ex.Add); println("${h.e is Ex.Add}") }; else -> println("bad") } }
        else -> println("bad")
    }
    h.r = R(6)
    if (h.r != null) { h = mk(20); println("${h.r == null}") }
    println("end")
}
"#,
        b"~1\ntrue -1\n~2\ntrue\n~3\ntrue\n~4\n1 3\ntrue\n~11\n~5\ntrue\n~6\nfalse\nend\n~30\n~20\n",
    );
}

/// 分支里的 `?`、`continue`、`break` 与提前返回：临时父对象已在进入分支前析构，局部恰好析构一次。
#[test]
fn early_exits_from_tested_branches_drop_once() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ex { Own(r: R), Text(s: String) }
class H(var e: Ex, var r: R?, val s: String)
fun mk(n: Int): H = H(Ex.Own(R(n)), R(n + 1), "s")
fun g(n: Int): Result<Int, String> { if (n > 0) { return Err("e${n}") }; return Ok(n) }
fun go(n: Int): Result<Int, String> {
    val h = mk(10)
    when (mk(1).e) { is Ex.Own -> { val x = g(n)?; println("x${x}") }; else -> println("bad") }
    if (mk(3).r != null) { println("r") }
    when (h.s) { "s" -> { val z = g(n)?; println("z${z}") }; else -> println("bad") }
    return Ok(1)
}
fun main(): Unit {
    for (i in 0..1) { val r = go(i); when (r) { is Ok -> println("ok"); is Err -> println(r.error) } }
    for (i in 0..2) {
        val h = mk(i * 10 + 20)
        when (h.e) { is Ex.Own -> { if (i == 0) { continue }; if (i == 1) { h.r = null; break } }; else -> println("bad") }
        println("bad")
    }
    println("end")
}
"#,
        b"~2\n~1\nx0\n~4\n~3\nr\nz0\n~11\n~10\nok\n~2\n~1\n~11\n~10\ne1\n~21\n~20\n~31\n~30\nend\n",
    );
}

/// 判定过的分支里照常使用同一对象的其他字段：写 Map、借出容器、遍历绑定的字段与临时枚举。
#[test]
fn tested_branches_use_sibling_fields_and_loop_bindings() {
    assert_both_native_entries(
        r#"
class R(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ex { Text(s: String), Own(r: R), Add }
class H(var m: MutableMap<String, Int>, var xs: MutableList<Int>, var e: Ex, var r: R?, val s: String) {
    inout fun go(): Int {
        when (this.e) { is Ex.Text -> { this.m["a"] = 4; this.e = Ex.Add }; else -> println("bad") }
        if (this.r != null) { this.m["b"] = 5; this.xs.add(1); this.r = null; push(&this.xs, 2) }
        when (this.s) { "k" -> { this.m["c"] = 6 }; else -> println("bad") }
        return this.m[this.s] ?: 0
    }
}
fun push(inout xs: MutableList<Int>, n: Int): Unit { xs.add(n) }
fun ex(n: Int): Ex = Ex.Own(R(n))
fun main(): Unit {
    val h = H(mutableMapOf("k" to 1), mutableListOf(1), Ex.Text("q"), R(1), "k")
    println("${h.go()} ${h.m["a"] ?: 0} ${h.m["b"] ?: 0} ${h.m["c"] ?: 0} ${h.xs.size} ${h.e is Ex.Add} ${h.r == null}")
    for (x in listOf(H(mutableMapOf("z" to 1), mutableListOf(1), ex(2), null, "x"))) {
        println("${x.r == null} ${x.e is Ex.Own}")
        when (x.e) { is Ex.Own -> println("own"); else -> println("bad") }
        when (x.s) { "x" -> println("x"); else -> println("bad") }
    }
    println("${ex(3) is Ex.Own}")
    println("end")
}
"#,
        b"~1\n1 4 5 6 3 true true\ntrue true\nown\nx\n~2\n~3\ntrue\nend\n",
    );
}

/// 字段不是稳定身份：判定不收窄它。条件求值期间主体仍被借用，不能移动或改写所有者。
#[test]
fn tested_fields_do_not_narrow_and_stay_borrowed_in_conditions() {
    let prelude = "enum class Ex { Num(s: String), Add }\nclass T(var e: Ex, var name: String, val n: T?) { inout fun reset(): String { this.name = \"c\"; this.e = Ex.Add; return \"a\" } }\n\
                   fun eat(own t: T): String = \"x\"\nfun main(): Unit { val t = T(Ex.Num(\"a\"), \"b\", null); ";
    for (label, body, code) in [
        (
            "payload",
            "when (t.e) { is Ex.Num -> println(t.e.s); else -> {} }",
            "L0113",
        ),
        (
            "move-field",
            "when (t.e) { is Ex.Num -> { val x = t.e }; else -> {} }",
            "L0132",
        ),
        (
            "non-null",
            "if (t.n != null) { println(t.n.name) }",
            "L0165",
        ),
        (
            "move-owner",
            "when (t.name) { eat(t) -> {}; else -> {} }",
            "L0135",
        ),
        (
            "rewrite",
            "when (t.name) { replace(&t.name, \"c\") -> {}; else -> {} }",
            "L0135",
        ),
        (
            "rewrite-by-method",
            "when (t.name) { t.reset() -> {}; else -> {} }",
            "L0135",
        ),
        (
            "rewrite-borrowed",
            "borrow val e = t.e; when (e) { is Ex.Num -> { t.reset(); println(e.s) }; else -> {} }",
            "L0135",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, format!("{prelude}{body} }}\n")).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("build")
            .arg(&source)
            .arg("-o")
            .arg(directory.join("out"))
            .output()
            .unwrap();
        assert_eq!(built.status.code(), Some(1), "{label}: {built:?}");
        let stderr = String::from_utf8_lossy(&built.stderr);
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{label}: {stderr}"
        );
    }
}
