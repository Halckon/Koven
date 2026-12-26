//! SPEC-1377：判空后原地改写对象；对字段里的对象调用 `inout` 方法。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Point(val id: Int, var n: Int, var name: String) {
    inout fun bump(): Unit { this.n += 1 }
    inout fun add(k: Int): Int { this.n += k
        return this.n }
    fun show(): String { return "${this.id}:${this.n}:${this.name}" }
}
class Holder(var res: Res, var point: Point, var xs: MutableList<Int>) {
    inout fun swap(own next: Res): Unit { this.res = next }
    inout fun step(): Unit { this.point.bump()
        point.add(5) }
}
fun point(id: Int): Point? { if (id == 0) { return null }
    return Point(id, 0, "p${id}") }
fun holder(id: Int): Holder? { if (id == 0) { return null }
    return Holder(Res(id), Point(id, 0, "p${id}"), mutableListOf(id)) }
fun checked(v: Int): Result<Int, String> { if (v > 3) { return Err("big") }
    return Ok(v) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 改写后的值对后续读取、`?.` 与整体移走都可见。
#[test]
fn a_narrowed_object_is_written_in_place() {
    check(
        r#"fun take(own p: Point): String { return p.show() }
fun main(): Unit {
    var p = point(1)
    if (p != null) {
        p.n = 7
        p.bump()
        p.n += p.n + 1
        println("${p.add(4)}")
    }
    println("${p?.n ?: 0}")
    if (p == null) { return }
    p.name = "${p.name}${p.name}"
    println(take(p))
}
"#,
        b"21\n21\n1:21:p1p1\n",
    );
}

/// 字段被替换时旧值立即析构，对象本身只析构一次。
#[test]
fn replacing_a_resource_field_through_a_narrowed_owner_drops_the_old_value_once() {
    check(
        r#"fun main(): Unit {
    var h = holder(1)
    if (h != null) {
        h.res = Res(5)
        h.swap(Res(6))
        println("mid ${h.res.id}")
        h.point.n = 3
        h.point.bump()
        h.xs.add(9)
        h.xs[0] += 1
        println("${h.point.n} ${h.xs.size} ${h.xs[0]}")
    }
    println("end")
}
"#,
        b"drop 1\ndrop 5\nmid 6\n4 2 2\nend\ndrop 6\n",
    );
}

/// 循环体内、`when` 分支内改写，以及实参里的 `?` 提前离开。
#[test]
fn narrowed_writes_survive_loops_arms_and_early_exits() {
    check(
        r#"fun run(v: Int): Result<Int, String> { var p = point(v)
    if (p != null) { p.n = checked(v)?
        p.n += checked(v + 1)?
        return Ok(p.n) }
    return Ok(0) }
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("${r.success}")
    is Err -> println(r.error) } }
fun main(): Unit {
    var p = point(1)
    if (p != null) {
        for (i in 0..<3) { if (i == 1) { p.n = 10 } else { p.bump() } }
        println(p.show())
    }
    when (p) { null -> println("none")
        else -> { p.n = 4
            p.bump() } }
    println("${p?.n ?: 0}")
    while (p != null) { p.n += 1
        if (p.n > 7) { println("${p.n}")
            p = null } }
    show(run(1))
    show(run(3))
    show(run(0))
}
"#,
        b"1:11:p1\n5\n8\n3\nbig\n0\n",
    );
}

/// 非空对象同样如此：接收者是字段链，沿途逐层独占借用。
#[test]
fn an_inout_method_runs_on_an_object_field() {
    check(
        r#"class Outer(var inner: Holder) {}
fun through(inout o: Outer): Unit { o.inner.point.bump()
    o.inner.step() }
fun main(): Unit {
    var o = Outer(Holder(Res(1), Point(1, 0, "p"), mutableListOf(1)))
    through(&o)
    println("${o.inner.point.n + o.inner.point.add(o.inner.xs.size)}")
    o.inner.swap(Res(2))
    println("end")
}
"#,
        b"15\ndrop 1\nend\ndrop 2\n",
    );
}
