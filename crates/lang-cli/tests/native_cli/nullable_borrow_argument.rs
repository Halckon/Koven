//! SPEC-1369：非空的文本、顺序容器与对象可以直接借给 `T?` 形参，不移走也不复制。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Node(val res: Res, val name: String, val xs: List<Int>)
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun numbers(size: Int): MutableList<Int>? { if (size == 0) { return null }
    return mutableListOf(size, size) }
fun idOf(x: Res?): Int { if (x == null) { return 0 }
    return x.id }
fun count(xs: MutableList<Int>?): Int { if (xs == null) { return 9 }
    return xs.size }
fun both(x: Res?, xs: List<Int>?, name: String?): Int { return (x?.id ?: 0) * 100 + (xs?.size ?: 0) * 10 + (name?.length ?: 0) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 局部、借用形参与判空后的值都可借出；空容器不是空值。
#[test]
fn names_are_lent_without_moving() {
    check(
        r#"fun forward(x: Res): Int { return idOf(x) }
fun forwardNullable(xs: MutableList<Int>?): Int { if (xs == null) { return 7 }
    return count(xs) }
fun main(): Unit {
    var empty = mutableListOf<Int>()
    println("${count(empty)} ${count(null)}")
    empty.add(1)
    println("${count(empty)} ${forwardNullable(empty)} ${forwardNullable(null)}")
    val r = Res(3)
    println("${idOf(r)} ${forward(r)} ${r.id}")
    val maybe = res(4)
    if (maybe == null) { return }
    println("${idOf(maybe)} ${forward(maybe)} ${maybe.id}")
    var xs = numbers(2)
    while (xs != null) { println("${count(xs)}")
        xs = null }
}
"#,
        b"0 9\n1 1 7\n3 3 3\n4 4 4\n2\ndrop 4\ndrop 3\n",
    );
}

/// 字段、元素、遍历变量与 `when` 的非空分支同样借出原值；多个实参互不影响。
#[test]
fn projections_are_lent_without_moving() {
    check(
        r#"fun main(): Unit {
    val n = Node(Res(1), "a" + "b", listOf(1, 2, 3))
    println("${both(n.res, n.xs, n.name)} ${both(n.res, null, n.name)} ${idOf(n.res)}")
    val items = mutableListOf(Res(5), Res(6))
    println("${idOf(items[1])} ${idOf(items[0])}")
    for (item in items) { println("${idOf(item)}") }
    val maybe = res(8)
    when (maybe) { null -> println("none")
        else -> println("${idOf(maybe)}") }
}
"#,
        b"132 102 1\n6 5\n5\n6\n8\ndrop 8\ndrop 6\ndrop 5\ndrop 1\n",
    );
}
