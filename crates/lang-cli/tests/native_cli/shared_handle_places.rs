//! SPEC-1382 (N08)：就地读取 value class 字段与容器元素里的 `Rc`、`Box` 句柄；只借用句柄，不移出。
use super::assert_both_native_entries;

/// `share()` 只增加计数，目标在全部句柄释放后恰好析构一次。
#[test]
fn handles_in_value_class_fields_are_read_in_place() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
value class V(val r: Rc<D>, val k: Int)
value class P(val x: Int)
value class W(val b: Box<P>, val k: Int)
fun show(v: V): Int { return v.r.value.n + v.k }
fun main(): Unit { val v = V(Rc<D>(D(1)), 5)
    println("${v.r.value.n} ${show(v)}")
    val s = v.r.share()
    println("${s.value.n}")
    val w = W(Box<P>(P(3)), 1)
    println("${w.b.value.x} ${w.k}")
    println("end") }
"#,
        b"1 6\n1\n3 1\nend\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
value class V(val r: Rc<D>, val k: Int)
value class P(val x: Int)
value class W(val b: Box<P>, val k: Int)
fun mk(ok: Boolean): Result<V, String> { if (ok) { return Ok(V(Rc<D>(D(1)), 2)) }
    return Err("bad") }
fun main(): Unit { for (i in 0..<2) { val m = mk(i == 0)
    when (m) { is Ok -> println("${m.success.r.value.n} ${m.success.k}")
        is Err -> println(m.error) } } }
"#,
        b"1 2\ndrop 1\nbad\n",
    );
}

/// 元素、元素字段中的 `Rc` 都可读取、共享与传参；每个目标恰好析构一次。
#[test]
fn shared_handles_in_elements_are_read_in_place() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
value class V(val r: Rc<D>, val k: Int)
value class P(val x: Int)
value class W(val b: Box<P>, val k: Int)
class H(val r: Rc<D>)
fun f(d: D): Int { return d.n * 10 }
fun show(xs: List<Rc<D>>): Int { return xs[1].value.n }
fun main(): Unit { val xs = listOf(Rc<D>(D(1)), Rc<D>(D(2)))
    println("${xs[0].value.n} ${show(xs)}")
    println("${f(xs[1].value)}")
    val s = xs[0].share()
    println("${s.value.n}")
    val hs = listOf(H(Rc<D>(D(3))))
    println("${hs[0].r.value.n}")
    val t = hs[0].r.share()
    val vs = listOf(V(Rc<D>(D(4)), 1))
    println("${vs[0].r.value.n}")
    println("end") }
"#,
        b"1 2\n20\n1\n3\n4\nend\ndrop 4\ndrop 3\ndrop 2\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"fun main(): Unit { val xs = listOf(Rc<Int>(7))
    println("${xs[0].value}")
    val y = xs[0].value + 1
    println("${y}") }
"#,
        b"7\n8\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun main(): Unit { val xs = listOf(Rc<D>(D(1)), Rc<D>(D(2)))
    for (i in 0..<2) { if (xs[i].value.n > 1 && xs[1 - i].value.n == 1) { println("hit ${i}") } }
    var t = 0
    while (t < 2) { t = t + xs[t].value.n }
    println("${t}") }
"#,
        b"hit 1\n3\ndrop 2\ndrop 1\n",
    );
}
