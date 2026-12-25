//! SPEC-1371：字段链里的 `String` 就地借给插值与同步调用。
use super::assert_both_native_entries;

#[test]
fn nested_string_fields_are_borrowed_in_place() {
    assert_both_native_entries(
        r#"class A(val s: String)
class B(val a: A)
value class V(val s: String, val n: Int)
class C(val b: B, val v: V) {
    fun show(): Unit {
        println("${b.a.s}${this.b.a.s}${v.s}")
        println(b.a.s)
    }
}
fun show(c: C): Unit {
    println("[${c.b.a.s}|${c.v.s}|${c.v.n}]")
    println(c.b.a.s)
}
fun main() {
    val c = C(B(A("deep")), V("val", 2))
    println("${c.b.a.s}!${c.v.s}")
    println(c.b.a.s)
    println(c.v.s)
    val v = V("own", 1)
    println(v.s)
    show(c)
    c.show()
    val copy = c.b.a.s.clone()
    println(copy)
}
"#,
        b"deep!val\ndeep\nval\nown\n[deep|val|2]\ndeep\ndeepdeepval\ndeep\ndeep\n",
    );
}

/// `own` 形参、判空收窄与独占形参都是可读所有者，读取后仍可继续使用。
#[test]
fn every_named_owner_kind_lends_its_string_field() {
    assert_both_native_entries(
        r#"class A(val s: String, var n: Int) {
    inout fun bump(): Unit {
        n = n + 1
        println("${s}${this.s}${n}")
    }
}
class B(val a: A)
fun consume(own a: A): Unit {
    println("${a.s}${a.n}")
    println(a.s)
}
fun narrowed(b: B?): Unit {
    if (b != null) {
        println("${b.a.s}${b.a.n}")
        println(b.a.s)
    } else {
        println("none")
    }
}
fun exclusive(inout a: A): Unit {
    println("${a.s}${a.n}")
    a.n = a.n + 1
}
fun main() {
    consume(A("own", 1))
    narrowed(B(A("some", 2)))
    narrowed(null)
    val local: B? = B(A("local", 6))
    if (local != null) { println("${local.a.s}${local.a.n}") }
    var a = A("mut", 3)
    a.bump()
    exclusive(&a)
    println("${a.s}${a.n}")
}
"#,
        b"own1\nown\nsome2\nsome\nnone\nlocal6\nmutmut4\nmut4\nmut5\n",
    );
}

/// 借用在片段追加或调用返回后立即归还，所有者仍在原有清理点各析构一次。
#[test]
fn field_loans_do_not_move_or_repeat_owner_drops() {
    assert_both_native_entries(
        r#"class A(val s: String) { deinit() { println("drop ${this.s}") } }
class B(val a: A)
fun two(x: String, y: String): Unit { println("${x}-${y}") }
fun length(x: String): Int = if (x == "x") 1 else 2
fun own(own b: B): Unit {
    println("${b.a.s}")
    println("own-end")
}
fun main() {
    val b = B(A("x"))
    println("${b.a.s}${length(b.a.s)}")
    val c = B(A("y"))
    two(c.a.s, b.a.s)
    own(B(A("z")))
    println("end")
}
"#,
        b"x1\ny-x\nz\nown-end\ndrop z\nend\ndrop y\ndrop x\n",
    );
}

/// 临时父对象按片段顺序只求值一次，在整个字符串拼好、交给 `println` 之前退役。
#[test]
fn temporary_parents_are_evaluated_once_and_retired_before_output() {
    assert_both_native_entries(
        r#"class A(val s: String) { deinit() { println("drop ${this.s}") } }
class B(val a: A)
value class V(val s: String, val n: Int)
fun make(s: String): B {
    println("make ${s}")
    return B(A(s.clone()))
}
fun value(): V = V("vv", 1)
fun main() {
    println("<${make("t").a.s}|${(make("u")).a.s}>")
    println("${B(A("ctor")).a.s}${value().s}")
    println("end")
}
"#,
        b"make t\nmake u\ndrop u\ndrop t\n<t|u>\ndrop ctor\nctorvv\nend\n",
    );
}

/// 后续片段提前返回时，已经求值的临时父对象仍恰好析构一次。
#[test]
fn abandoned_interpolation_retires_the_temporary_parent() {
    assert_both_native_entries(
        r#"class A(val s: String) { deinit() { println("drop ${this.s}") } }
fun make(s: String): A = A(s.clone())
fun f(stop: Boolean): Int {
    println("<${make("t").s}|${if (stop) { return 1 } else { 2 }}>")
    return 3
}
fun main() {
    println("${f(true)}")
    println("${f(false)}")
}
"#,
        b"drop t\n1\ndrop t\n<t|2>\n3\n",
    );
}

/// 可空局部与 own 形参经提前返回收窄后可反复借用字段；非空 owner 恰好析构一次，空值路径不析构（SPEC-1334）。
#[test]
fn early_return_narrowed_owner_lends_its_string_field() {
    assert_both_native_entries(
        r#"class A(val s: String) { deinit() { println("drop ${this.s}") } }
fun make(b: Boolean): A? = if (b) A("l" + "m") else null
fun local(b: Boolean) {
    val a = make(b)
    if (a == null) { println("none"); return }
    println("${a.s}|${a.s}")
    println("tail")
}
fun owned(own o: A?): Int {
    if (o == null) { return 0 }
    for (i in 0..<2) { println("${i}${o.s}") }
    return 1
}
fun main() {
    local(true)
    local(false)
    println("${owned(A("q" + "r"))} ${owned(null)}")
}
"#,
        b"lm|lm\ntail\ndrop lm\nnone\n0qr\n1qr\ndrop qr\n1 0\n",
    );
}
