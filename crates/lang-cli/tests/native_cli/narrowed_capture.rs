//! SPEC-1378：闭包读取外层已判空的绑定。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Point(val id: Int, val name: String) { fun show(): String { return "${this.id}:${this.name}" } }
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun point(id: Int): Point? { if (id == 0) { return null }
    return Point(id, "p${id}") }
fun numbers(n: Int): MutableList<Int>? { if (n == 0) { return null }
    return mutableListOf(n, n + 1) }
fun word(n: Int): String? { if (n == 0) { return null }
    return "w${n}" }
fun call(f: () -> Int): Int { return f() }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 借用捕获可以反复调用，调用后外层仍可读取。
#[test]
fn a_closure_reads_a_narrowed_capture_repeatedly() {
    check(
        r#"fun main(): Unit {
    val p = point(1)
    if (p == null) { return }
    val show = { println(p.show())
        for (i in 0..<2) { println("${p.id + i}") } }
    show()
    show()
    println(p.name)
    val s = word(2)
    if (s != null) { val f = { "${s}?" }
        println("${f()} ${s}") }
    val q = point(4)
    when (q) { null -> println("none")
        else -> println("${call({ q.id })}") }
}
"#,
        b"1:p1\n1\n2\n1:p1\n1\n2\np1\nw2? w2\n4\n",
    );
}

/// 容器可以取大小、下标与遍历。
#[test]
fn a_closure_reads_a_narrowed_container() {
    check(
        r#"fun main(): Unit {
    val xs = numbers(3)
    if (xs != null) {
        val sum = { var total = 0
            for (x in xs) { total += x }
            total }
        println("${sum()} ${call({ xs.size + xs[0] })} ${xs.size}")
    }
}
"#,
        b"7 5 2\n",
    );
}

/// `move` 闭包接管可空绑定，载荷随闭包析构一次。
#[test]
fn a_move_closure_owns_the_narrowed_binding() {
    check(
        r#"fun main(): Unit {
    val r = res(3)
    if (r == null) { return }
    val f = move { r.id + 1 }
    println("${f()} ${f()}")
    println("end")
}
"#,
        b"4 4\nend\ndrop 3\n",
    );
}
