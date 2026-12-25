//! SPEC-1369：`a ?: b` 的右侧可以是任何只读取的表达式，且只在左侧为空时求值。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Node(val res: Res, val name: String, val xs: List<Int>)
fun node(id: Int): Node { return Node(Res(id), "n" + "x", listOf(id, id + 1)) }
fun numbers(size: Int): MutableList<Int>? { if (size == 0) { return null }
    return mutableListOf(size, size) }
fun table(size: Int): MutableMap<String, Int>? { if (size == 0) { return null }
    return mutableMapOf("k" to size) }
fun idOf(x: Res?): Int { return x?.id ?: 0 }
fun missing(): Int? { return null }
fun found(): Int? { return 1 }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 字段、长度、下标、运算与借用调用都只读取调用方的值，之后仍可使用。
#[test]
fn a_fallback_may_read_the_callers_values() {
    check(
        r#"fun main(): Unit {
    val n = node(3)
    val m = mapOf("a" to 1)
    println("${missing() ?: n.res.id} ${missing() ?: n.xs[1]} ${missing() ?: n.xs.size}")
    println("${missing() ?: n.name.length} ${missing() ?: (n.res.id * 2 + m.size)}")
    println("${missing() ?: idOf(n.res)} ${missing() ?: idOf(null)} ${m["z"] ?: n.xs[0]}")
    println("${missing() ?: missing() ?: n.res.id} ${found() ?: n.res.id}")
    val flag: Boolean? = null
    if (flag ?: (n.name == "nx" && n.xs.size == 2)) { println("same") }
}
"#,
        b"3 4 2\n2 7\n3 0 3\n3 1\nsame\ndrop 3\n",
    );
}

/// 右侧的临时值只在被求值时产生，并恰好析构一次；左侧非空时不求值。
#[test]
fn a_skipped_fallback_creates_nothing() {
    check(
        r#"fun main(): Unit {
    println("${missing() ?: Res(1).id}")
    println("${found() ?: Res(2).id}")
    println("${missing() ?: idOf(Res(3))}")
    println("${found() ?: idOf(Res(4))}")
    val last = Res(5)
    val value = found() ?: last.id
    println("${value}")
}
"#,
        b"drop 1\n1\n1\ndrop 3\n3\n1\n1\ndrop 5\n",
    );
}

/// 判空后的容器改写过，再只在右侧读取：两条边汇合后仍可继续使用。
#[test]
fn a_fallback_reads_a_mutated_narrowed_container() {
    check(
        r#"fun main(): Unit {
    var xs = numbers(1)
    if (xs == null) { return }
    for (i in 0..<3) {
        xs.add(i)
        val y: Int? = if (i == 1) { null } else { i }
        println("${y ?: xs[xs.size - 1] + 10}")
    }
    xs.add(9)
    println("${found() ?: xs.size} ${missing() ?: xs.size} ${xs.size}")
}
"#,
        b"0\n11\n2\n1 6 6\n",
    );
}

/// `调用()?.size` 的容器在读取长度后析构一次，空值边不析构载荷。
#[test]
fn the_length_of_a_nullable_call_result_is_read_once() {
    check(
        r#"fun items(size: Int): MutableList<Res>? { if (size == 0) { return null }
    return mutableListOf(Res(size)) }
fun main(): Unit {
    println("${items(0)?.size ?: 7}")
    println("${items(4)?.size ?: 7}")
    println("${table(0)?.size ?: 7} ${table(2)?.size ?: 7}")
    val size = (numbers(3))?.size
    println("${size ?: 0}")
    if (numbers(2)?.size == 2) { println("two") }
}
"#,
        b"7\ndrop 4\n1\n7 1\n2\ntwo\n",
    );
}
