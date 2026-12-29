//! SPEC-1521：`first`、`last`、`requireValue` 与普通借用函数的结果直接用在只读位置。
use super::*;

const HELPERS: &str = r#"import koven.algorithms.*
class R(val n: Int) { deinit() { println("~${this.n}") } }
class C(val name: String, val n: Int, val r: R) { fun top(): borrow R from this = this.r }
value class V(val a: String, val b: Int)
value class P(val x: Int, val y: Int)
class Bag(val cs: MutableList<C>, val ns: MutableList<Int>) {
    fun show(): String { return "${this.ns.first()}/${this.cs.last().name}" }
}
fun mk(n: Int): C { return C("c${n}", n, R(n)) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 标量、String、值类与普通类元素；字段链可以多层，容器也可以是字段或 `inout` 形参。
#[test]
fn results_are_read_in_interpolations_comparisons_and_members() {
    check(
        r#"fun edit(inout ns: MutableList<Int>): Unit {
    println("${ns.first()}")
    ns.add(3)
    if (ns.last() == 3) { println("three") }
}
fun <T : Display> gen(xs: List<T>): String { return "<${xs.first()}>" }
fun main(): Unit {
    val ss = listOf("a", "b")
    println("${ss.first()}${(ss.last())} ${ss.first() == ss.last()} ${ss.first() < "b"}")
    val vs = listOf(V("p", 5))
    println("${vs.first().a}${vs.first().b} ${vs.first() == vs.last()}")
    println("${listOf(P(1, 2)).size} ${gen(ss)}${gen(listOf(4))}")
    val os: List<String?> = listOf(null, "t")
    println("${os.first() == null} ${os.last() == "t"}")
    var ns = mutableListOf(1)
    edit(&ns)
    while (ns.last() < 5) { ns.add(ns.size + 5) }
    println("${ns.size}")
}
"#,
        b"ab false true\np5 true\n1 <a><4>\ntrue true\n1\nthree\n3\n",
    );
    check(
        r#"fun pick(borrow c: C, i: Int): borrow R from c = c.r
fun add(own a: Int, b: Int): Int { return a + b }
fun main(): Unit {
    val cs = listOf(mk(1), mk(2))
    println("${cs.first().name}${cs.last().r.n}")
    val n = cs.first().n
    println("${n} ${add(cs.last().n, cs.first().n)} ${cs.last().n * 2}")
    if (cs.last().r.n >= 2 && cs.first().name != "x") { println("yes") }
    val c = mk(4)
    println("${c.top().n} ${pick(c, cs.first().n).n}")
    println("end")
}
"#,
        b"c12\n1 3 4\nyes\n4 4\nend\n~4\n~2\n~1\n",
    );
    check(
        r#"fun main(): Unit {
    val b = Bag(mutableListOf(mk(1)), mutableListOf(5))
    println("${b.show()} ${b.ns.first() == 5}")
    val f = { -> "${b.cs.first().name}" }
    println(f())
    var m = mutableMapOf("k" to mk(3))
    println("${m.requireValue("k").name} ${m.requireValue("k").r.n == 3}")
    m.remove("k")
    println("end")
}
"#,
        b"5/c1 true\nc1\nc3 true\n~3\nend\n~1\n",
    );
}

/// 来源在使用处之后按最后使用析构；插值中途返回时，已借出的来源也只析构一次。
#[test]
fn the_source_outlives_the_use_and_early_exits_release_it_once() {
    check(
        r#"fun part(own cs: List<C>, m: Int?): Int {
    val s = "${cs.first().name}${cs.last().r.n}${m ?: return 9}"
    println(s)
    return 0
}
fun last(own ss: List<String>): String { return "<${ss.last()}>" }
fun main(): Unit {
    println("${part(listOf(mk(7)), null)}")
    println("${part(listOf(mk(8)), 1)}")
    println(last(listOf("a", "b")))
    for (i in 0..<3) {
        val cs = listOf(mk(i))
        if (cs.first().n == 1) { println("brk"); break }
        println("${cs.last().name}")
    }
    var ns = mutableListOf(1)
    println("${ns.first()}")
    ns.add(2)
    println("${ns.last()}")
}
"#,
        b"~7\n9\nc881\n~8\n0\n<b>\nc0\n~0\nbrk\n~1\n1\n2\n",
    );
}

/// 空容器和缺失的键照常 abort，之前的输出保留。
#[test]
fn an_empty_container_or_a_missing_key_still_aborts() {
    for (read, message) in [
        (
            "val xs: List<Int> = listOf(); println(\"${xs.first()}\")",
            "out of bounds",
        ),
        (
            "val m = mapOf(\"a\" to 1); println(\"${m.requireValue(\"b\")}\")",
            "missing key",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(
            &source,
            format!("{HELPERS}fun main(): Unit {{ println(\"start\"); {read} }}"),
        )
        .unwrap();
        let result = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(result.status.code(), Some(134), "{result:?}");
        assert_eq!(result.stdout, b"start\n");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(message), "{stderr}");
    }
}
