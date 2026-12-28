//! SPEC-1394：可空的 MoveOnly 值类判空后等同非空——读字段、调方法、借用、移走与 Elvis。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

const RECORD: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
value class Inner(val tag: String, val n: Int)
value class Rec(val name: String, val res: Res, val inner: Inner) {
    fun title(): String { return "<${this.name}>" }
    fun big(): Boolean = this.inner.n > 10
}
fun find(k: Int): Rec? {
    if (k == 0) { return null }
    return Rec("r${k}", Res(k), Inner("t${k}", k * 10))
}
fun show(r: Rec): Unit { println("${r.name}/${r.res.id}/${r.inner.tag}/${r.inner.n}") }
fun eat(own r: Rec): Unit { println("eat ${r.name}") }
fun size(s: String): Int = s.length
"#;

fn assert_record_program(body: &str, stdout: &[u8]) {
    assert_both_native_entries(&format!("{RECORD}{body}"), stdout);
}

/// `if`、早退与 `when` 的非空分支都只借用载荷：读完仍归原绑定，作用域结束时析构一次。
#[test]
fn a_narrowed_local_reads_fields_and_calls_methods() {
    assert_record_program(
        r#"fun inside(k: Int): Unit {
    val u = find(k)
    if (u != null) {
        println(u.name)
        println("${u.res.id} ${u.inner.n} ${size(u.name)} ${size(u.inner.tag)}")
        println(u.inner.tag)
        println(u.title())
        println("${u.big()}")
    } else { println("none") }
    println("end")
}
fun early(k: Int): Int {
    val u = find(k)
    if (u == null) { return -1 }
    println(u.name)
    show(u)
    show(u)
    return u.inner.n + u.name.length
}
fun arms(k: Int): Unit {
    val u = find(k)
    when (u) {
        null -> println("none")
        else -> { println(u.name)
            println("${u.inner.n}")
            show(u) }
    }
    println("end")
}
fun main(): Unit {
    inside(0)
    inside(2)
    println("${early(0)}")
    println("${early(3)}")
    arms(0)
    arms(4)
}
"#,
        b"none\nend\nr2\n2 20 2 2\nt2\n<r2>\ntrue\nend\ndrop 2\n-1\nr3\nr3/3/t3/30\nr3/3/t3/30\ndrop 3\n32\nnone\nend\nr4\n40\nr4/4/t4/40\nend\ndrop 4\n",
    );
}
