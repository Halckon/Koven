//! SPEC-1520：`for` 遍历 `this` 字段、字段链、容器元素与 `inout` 形参时共享借用来源，
//! 每个出口归还借用，容器仍由原所有者析构一次。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

const HELPERS: &str = r#"class Res(val n: Int) { deinit() { println("~${this.n}") } }
enum class Ev { Num(n: Int), Txt(s: String) }
value class Tag(val name: String, val n: Int)
class Box2(var xs: MutableList<Res>, var m: MutableMap<String, Int>, var n: Int) {
    deinit() { println("~box") }
}
class Outer(var inner: Box2)
"#;

fn check(body: &str, expected: &[u8]) {
    let (imports, body) = match body.strip_prefix("import koven.algorithms.*\n") {
        Some(rest) => ("import koven.algorithms.*\n", rest),
        None => ("", body),
    };
    assert_both_native_entries(&format!("{imports}{HELPERS}{body}"), expected);
}

/// `this` 字段在共享与独占方法里都可遍历；循环内可写其他字段，循环后可改写该字段。
#[test]
fn receiver_fields_are_borrowed_for_the_whole_loop() {
    check(
        r#"class Shelf(var xs: MutableList<Res>, var m: MutableMap<String, Int>, var total: Int) {
    borrow fun show(): Unit {
        for (x in this.xs) { println("${x.n}") }
        for ((k, v) in this.m) { println("${k}=${v}") }
    }
    inout fun sum(): Unit {
        for (x in this.xs) { this.total += x.n }
        for ((k, v) in this.m) { this.total += v }
        this.xs.add(Res(3))
        this.m["b"] = this.total
    }
    borrow fun find(n: Int): Boolean {
        for (x in this.xs) { if (x.n == n) { return true } }
        return false
    }
}
fun main(): Unit {
    var s = Shelf(mutableListOf(Res(1), Res(2)), mutableMapOf("a" to 4), 0)
    s.show()
    s.sum()
    s.show()
    println("${s.total} ${s.find(3)} ${s.find(9)}")
}
"#,
        b"1\n2\na=4\n1\n2\n3\na=4\nb=7\n7 true false\n~3\n~2\n~1\n",
    );
}

/// 具名对象的字段、多层字段链与判空收窄后的对象。
#[test]
fn named_field_chains_supply_lists_and_maps() {
    check(
        r#"fun walk(b: Box2): Unit {
    for (x in b.xs) { for ((k, v) in b.m) { println("${x.n}${k}${v}") } }
}
fun edit(inout b: Box2): Unit {
    for (x in b.xs) { if (x.n == 1) { continue }; b.n += x.n }
    b.xs.add(Res(5))
    for ((k, v) in b.m) { b.n += v }
}
fun maybe(b: Box2?): Int {
    if (b != null) { for (x in b.xs) { if (x.n > 1) { return x.n } } }
    return 0
}
fun main(): Unit {
    var o = Outer(Box2(mutableListOf(Res(1), Res(2)), mutableMapOf("a" to 7), 0))
    var c = Box2(mutableListOf(Res(3)), mutableMapOf("z" to 6), 0)
    for (x in c.xs) { c.n += x.n; c.m["y"] = c.n }
    for ((k, v) in c.m) { c.n = c.n * v }
    println("${c.n}")
    for (x in o.inner.xs) { println("${x.n}") }
    for ((k, v) in o.inner.m) { println("${k}${v}") }
    walk(o.inner)
    edit(&o.inner)
    println("${o.inner.n} ${o.inner.xs.size}")
    println("${maybe(Box2(mutableListOf(Res(8)), mutableMapOf(), 0))}")
}
"#,
        b"54\n1\n2\na7\n1a7\n2a7\n9 3\n~box\n~8\n8\n~box\n~3\n~box\n~5\n~2\n~1\n",
    );
}

/// 下标只求值一次，元素容器在循环后仍属于外层容器；越界沿用普通下标的中止。
#[test]
fn container_elements_are_indexed_once() {
    check(
        r#"class Grid(val rows: List<List<Int>>) {
    borrow fun row(i: Int): Unit { for (x in this.rows[i]) { println("r${x}") } }
}
fun at(i: Int): Int { println("at${i}"); return i }
fun main(): Unit {
    var g = mutableListOf(mutableListOf(Res(1), Res(2)), mutableListOf(Res(3)))
    for (x in g[at(0)]) { if (x.n == 2) { break }; println("${x.n}") }
    g.add(mutableListOf(Res(4)))
    var i = 0
    while (i < g.size) {
        for (x in g[i]) { println("${i}:${x.n}") }
        i += 1
    }
    val ms = listOf(mapOf("a" to 1), mapOf("b" to 2))
    for ((k, v) in ms[at(1)]) { println("${k}${v}") }
    val deep = listOf(listOf(listOf(6, 7)))
    for (x in deep[0][at(0)]) { println("${x}") }
    Grid(listOf(listOf(8), listOf(9))).row(1)
    println("end")
}
"#,
        b"at0\n1\n0:1\n0:2\n1:3\n2:4\nat1\nb2\nat0\n6\n7\nr9\nend\n~4\n~3\n~2\n~1\n",
    );
}

/// `inout` 形参只建立共享再借用，结束后恢复独占能力。
#[test]
fn inout_parameters_are_reborrowed_and_restored() {
    check(
        r#"fun grow(inout xs: MutableList<Res>): Int {
    var s = 0
    for (x in xs) { for (y in xs) { s += x.n * y.n } }
    xs.add(Res(s))
    for (x in xs) { if (x.n == s) { return s } }
    return 0
}
fun fill(inout m: MutableMap<String, Int>): Unit {
    var t = 0
    for ((k, v) in m) { if (k == "skip") { continue }; t += v }
    m["sum"] = t
}
fun main(): Unit {
    var xs = mutableListOf(Res(1), Res(2))
    println("${grow(&xs)} ${xs.size}")
    var m = mutableMapOf("a" to 1, "skip" to 5, "b" to 2)
    fill(&m)
    for ((k, v) in m) { println("${k}${v}") }
    var none: MutableList<Res> = mutableListOf()
    println("${grow(&none)}")
}
"#,
        b"9 3\na1\nskip5\nb2\nsum3\n0\n~0\n~9\n~2\n~1\n",
    );
}

/// 元素类型矩阵与空容器；`?` 从嵌套循环离开时逐层归还来源。
#[test]
fn element_types_and_result_propagation() {
    check(
        r#"class All(val ss: List<String>, val es: List<Ev>, val ts: List<Tag>, val ns: List<Int?>, val none: Map<String, Res>) {
    borrow fun show(): Unit {
        for (s in this.ss) { println("${s} ${s.length}") }
        for (e in this.es) { when (e) { is Ev.Num -> println("${e.n}"); is Ev.Txt -> println(e.s) } }
        for ((name, n) in this.ts) { println("${name}${n}") }
        for (n in this.ns) { if (n != null) { println("${n + 1}") } else { println("nil") } }
        for ((k, v) in this.none) { println(k) }
    }
}
fun parse(n: Int): Result<Int, String> { if (n == 2) { return Err("two") }; return Ok(n) }
class Rows(val rows: List<List<Int>>) {
    borrow fun sum(): Result<Int, String> {
        var s = 0
        for (row in this.rows) { for (n in row) { s += parse(n)? } }
        for (n in this.rows[0]) { s += parse(n)? }
        return Ok(s)
    }
}
fun main(): Unit {
    All(listOf("ab", "c"), listOf(Ev.Num(4), Ev.Txt("t")), listOf(Tag("p", 1)), listOf(1, null), mapOf()).show()
    val good = Rows(listOf(listOf(1, 3), listOf(5))).sum()
    println("${good is Ok}")
    val bad = Rows(listOf(listOf(1), listOf(2))).sum()
    println("${bad is Ok}")
}
"#,
        b"ab 2\nc 1\n4\nt\np1\n2\nnil\ntrue\nfalse\n",
    );
}

/// 循环内写同一对象的其他字段：容器、Map、内层对象的容器，以及判空后的元素读取。
#[test]
fn sibling_fields_stay_writable_inside_the_loop() {
    check(
        r#"class Inner(var ys: MutableList<Int>)
class Bag(var xs: MutableList<Int>, var m: MutableMap<Int, Int>, var log: String, var inner: Inner) {
    borrow fun size(): Int { return this.xs.size }
}
class Notes(var ss: List<String?>, var log: String) {
    inout fun join(): Unit { for (s in this.ss) { if (s != null) { this.log = this.log + s } } }
}
fun main(): Unit {
    var b = Bag(mutableListOf(1, 2), mutableMapOf(7 to 8), "", Inner(mutableListOf()))
    for (x in b.xs) { b.m[x] = b.size(); b.inner.ys.add(x) }
    for ((k, v) in b.m) { b.xs.add(k); b.log = "${b.log}${v}" }
    println("${b.xs.size} ${b.m.size} ${b.log} ${b.inner.ys.size}")
    var n = Notes(listOf("ab", null, "c"), "")
    n.join()
    println(n.log)
}
"#,
        b"5 3 822 2\nabc\n",
    );
}

/// 声明函数的结果可直接作来源，由循环持有并在每个出口析构一次。
#[test]
fn call_results_are_iterated_without_a_binding() {
    check(
        r#"import koven.algorithms.*
fun make(): List<Int> { return listOf(3, 1, 2) }
fun check(n: Int): Result<Int, String> { if (n == 1) { return Err("one") }; return Ok(n) }
fun join(a: String, b: String): String { return a + b }
fun nested(xs: List<Int>): Result<String, String> {
    return Ok(join("${check(2)?}", if (xs.size > 0) {
        for (r in xs.map { x -> Res(x) }) { println("${check(r.n)?}") }
        "all"
    } else "none"))
}
fun main(): Unit {
    val xs = make()
    for (s in xs.map { x -> "v${x}" }) { if (s == "v1") { continue }; println(s) }
    for (r in xs.map { x -> Res(x) }) { if (r.n == 1) { break }; println("${r.n}") }
    for (x in make()) { for (y in xs.map { z -> z * x }) { println("${y}") } }
    println("${nested(xs) is Ok}")
}
"#,
        b"v3\nv2\n3\n~2\n~1\n~3\n9\n3\n6\n3\n1\n2\n6\n2\n4\n3\n~2\n~1\n~3\nfalse\n",
    );
}

/// 循环体内改写来源、来源的外层或整个根都与来源借用冲突。
#[test]
fn mutating_the_source_inside_the_loop_is_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("conflict.ko");
    for body in [
        "class C(var xs: MutableList<Int>) { inout fun f(): Unit { for (x in this.xs) { this.xs.add(x) } } }",
        "class C(var m: MutableMap<Int, Int>) { inout fun f(): Unit { for ((k, v) in this.m) { this.m[k] = v } } }",
        "class C(var xs: MutableList<Int>) { inout fun g(): Unit { this.xs.add(1) }\n inout fun f(): Unit { for (x in this.xs) { this.g() } } }",
        "class C(var xs: MutableList<Int>)\nfun f(): Unit { var c = C(mutableListOf(1)); for (x in c.xs) { c = C(mutableListOf(x)) } }",
        "fun f(inout xs: MutableList<Int>): Unit { for (x in xs) { xs.add(x) } }",
        "fun f(): Unit { var g = mutableListOf(mutableListOf(1)); for (x in g[0]) { g.add(mutableListOf(x)) } }",
        "fun f(): Unit { var g = mutableListOf(mutableListOf(1)); for (x in g[0]) { g[0].add(x) } }",
    ] {
        fs::write(&source, format!("{body}\nfun main(): Unit {{}}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{body}\n{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0135"),
            "{body}\n{output:?}"
        );
    }
}

#[test]
fn an_element_source_out_of_bounds_aborts() {
    let directory = TestDirectory::create();
    let source = directory.join("bounds.ko");
    fs::write(
        &source,
        "fun main(): Unit { val g = listOf(listOf(1)); var i = 1; println(\"go\"); for (x in g[i]) { println(\"${x}\") } }\n",
    )
    .unwrap();
    let output = run([OsStr::new("run"), source.as_os_str()]);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"go\n", "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("index 1 out of bounds"),
        "{output:?}"
    );
}
