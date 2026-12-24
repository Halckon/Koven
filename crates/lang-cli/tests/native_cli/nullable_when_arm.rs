//! SPEC-1376：`when (x) { null -> …; else -> … }` 的非空分支与判空后的 `if` 分支能力相同。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun numbers(size: Int): MutableList<Int>? { if (size == 0) { return null }
    return mutableListOf(size, size) }
fun word(id: Int): String? { if (id == 0) { return null }
    return "w${id}" }
fun count(own xs: MutableList<Int>): Int { return xs.size }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 容器、文本与 `Map` 在非空分支里可以读取、遍历、借出，之后仍归原绑定所有。
#[test]
fn a_non_null_arm_reads_the_subject_without_moving_it() {
    check(
        r#"fun size(xs: MutableList<Int>?): Int { return when (xs) { null -> 0
    else -> xs.size } }
fun total(m: Map<String, Int>?): Int { when (m) { null -> return 0
    else -> { var sum = 0
        for ((key, value) in m) { sum += value + key.length }
        return sum } } }
fun main(): Unit {
    val xs = numbers(2)
    when (xs) { null -> println("none")
        else -> { println("${xs.size} ${xs[1]} ${size(xs)}")
            for (x in xs) { println("${x}") } } }
    println("${size(xs)} ${size(null)} ${total(mapOf("a" to 3))} ${total(null)}")
    val name = word(5)
    when (name) { null -> println("none")
        else -> println("${name} ${name.length}") }
    val r = res(1)
    when (r) { null -> println("none")
        else -> { for (i in 0..<2) { println("${r.id + i}") } } }
    println("end")
}
"#,
        b"2 2 2\n2\n2\n2 0 4 0\nw5 2\n1\n2\nend\ndrop 1\n",
    );
}

/// 改写、替换与置空都作用于原绑定；被替换的值立即析构一次。
#[test]
fn a_non_null_arm_may_mutate_or_replace_the_subject() {
    check(
        r#"fun main(): Unit {
    var xs = numbers(3)
    when (xs) { null -> println("none")
        else -> { while (xs.size < 4) { xs.add(1) }
            println("${xs.size}") } }
    println("${xs?.size ?: 0}")
    var r = res(1)
    when (r) { null -> println("none")
        else -> { r = Res(r.id + 1) } }
    println("replaced")
    when (r) { null -> println("none")
        else -> { println("${r.id}")
            r = null
            println("cleared") } }
    println("${r == null}")
}
"#,
        b"4\n4\ndrop 1\nreplaced\n2\ndrop 2\ncleared\ntrue\n",
    );
}

/// 移走只发生在非空分支；另一分支没有载荷可析构。
#[test]
fn a_non_null_arm_may_move_the_subject_out() {
    check(
        r#"fun keep(own r: Res?): Res { when (r) { null -> return Res(9)
    else -> return r } }
fun main(): Unit {
    println("${keep(res(1)).id}")
    println("${keep(null).id}")
    val xs = numbers(4)
    when (xs) { null -> println("none")
        else -> println("${count(xs)}") }
    println("end")
    val r = res(3)
    when (r) { null -> println("none")
        else -> { val held = r
            println("held ${held.id}") } }
}
"#,
        b"drop 1\n1\ndrop 9\n9\n2\nend\nheld 3\ndrop 3\n",
    );
}

/// 分支可以产生自有结果；提前离开与嵌套 `when` 时两个主体各析构一次。
#[test]
fn a_nullable_when_may_produce_an_owned_value() {
    check(
        r#"fun label(r: Res?): String { return when (r) { null -> "none"
    else -> "id ${r.id}" } }
fun main(): Unit {
    for (i in 0..<2) { val r = res(i)
        println(label(r))
        val next: Res = when (r) { null -> Res(8)
            else -> Res(r.id * 10) }
        println("${next.id}") }
    val a = res(4)
    val xs = numbers(2)
    when (a) { null -> println("none")
        else -> when (xs) { null -> println("empty")
            else -> { for (x in xs) { if (x == 2) { println("${a.id} ${xs.size}")
                return } } } } }
    println("unreachable")
}
"#,
        b"none\n8\ndrop 8\nid 1\n10\ndrop 10\ndrop 1\n4 2\ndrop 4\n",
    );
}
