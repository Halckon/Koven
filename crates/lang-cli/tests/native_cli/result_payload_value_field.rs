//! SPEC-1374：窄化 `Result`／枚举载荷里的值类字段直接读取。
use super::assert_both_native_entries;

/// 泛型值类、非整数字段与 `own`／借用／局部载体都等价于先绑定载荷再读字段。
#[test]
fn narrowed_value_class_payloads_project_their_fields() {
    assert_both_native_entries(
        r#"value class B<T>(val v: T)
value class P(val c: Char, val d: Double, val b: B<Long>)
fun make(ok: Boolean): Result<P, B<Int>> {
    if (ok) { return Ok(P('x', 1.5, B(9L))) }
    return Err(B(7))
}
fun code(own r: Result<Int, B<Int>>): Int = when (r) {
    is Ok -> r.success
    is Err -> r.error.v
}
fun show(own r: Result<P, B<Int>>): Unit {
    when (r) {
        is Ok -> println("${r.success.c}${r.success.d}${r.success.b.v}")
        is Err -> println("${r.error.v}")
    }
}
fun borrowed(r: Result<P, String>): Unit {
    when (r) {
        is Ok -> println("${r.success.c}${r.success.d}${r.success.b.v}")
        is Err -> println(r.error)
    }
}
fun main() {
    println("${code(Err(B(3)))}${code(Ok(4))}")
    show(make(true))
    show(make(false))
    val r: Result<P, String> = Ok(P('y', 2.5, B(8L)))
    borrowed(r)
    borrowed(r)
    borrowed(Err("bad"))
    val local = make(false)
    when (local) {
        is Ok -> println("ok")
        is Err -> println("${local.error.v}${local.error.v}")
    }
}
"#,
        b"34\nx1.59\n7\ny2.58\ny2.58\nbad\n77\n",
    );
}

/// 读取 Copyable 载荷字段不移动载体：另一分支的资源仍只析构一次。
#[test]
fn payload_field_reads_leave_the_carrier_cleanup_unchanged() {
    assert_both_native_entries(
        r#"value class Q(val c: Char, val n: Int)
class D(val name: String) { deinit() { println("drop ${this.name}") } }
fun make(ok: Boolean): Result<Q, D> {
    if (ok) { return Ok(Q('q', 5)) }
    return Err(D("err"))
}
fun read(own r: Result<Q, D>): Int = when (r) {
    is Ok -> r.success.n + r.success.n
    is Err -> 0
}
fun main() {
    println("${read(make(true))}")
    println("${read(make(false))}")
    println("end")
}
"#,
        b"10\ndrop err\n0\nend\n",
    );
}
