//! SPEC-1368：判空后的自有可空容器可以原地改写，改写后仍按非空读取。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun numbers(first: Int): MutableList<Int>? { if (first > 0) { return mutableListOf(first, first + 1) }
    return null }
fun items(first: Int): MutableList<Res>? { if (first > 0) { return mutableListOf(Res(first), Res(first + 1)) }
    return null }
fun table(first: Int): MutableMap<String, Res>? { if (first > 0) { return mutableMapOf("k" to Res(first)) }
    return null }
fun check(n: Int): Result<Int, String> { if (n > 2) { return Err("big") }
    return Ok(n) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 每次改写都换掉载荷；实参里对同一容器的读取先于改写完成。
#[test]
fn every_mutation_is_visible_to_later_reads() {
    check(
        r#"fun main(): Unit {
    var xs = numbers(1)
    if (xs == null) { return }
    xs.add(xs.size)
    xs.add(xs[0] + xs[1])
    xs[0] = xs[1] + xs[2]
    xs[1] += 5
    println("${xs[0]} ${xs[1]} ${xs[2]} ${xs[3]}")
    xs.insertAt(1, 8)
    xs.swap(0, 1)
    println("${xs[0]} ${xs.removeAt(1)} ${xs.removeFirst()} ${xs.removeLast()} ${xs.size}")
    println("${xs.getOrNull(9) ?: 6}")
    xs.clear()
    println("${xs.size == 0}")
    xs = numbers(0)
    println("${xs == null}")
    xs = numbers(4)
    if (xs != null) { xs.add(1)
        println("${xs.size}") }
}
"#,
        b"4 7 2 3\n8 4 8 3 2\n6\ntrue\ntrue\n3\n",
    );
}

/// 只有一条分支改写时，汇合后两边都能继续读取；短路条件与 `when` 条件也一样。
#[test]
fn branches_may_mutate_on_one_side_only() {
    check(
        r#"fun run(grow: Boolean): Unit {
    var xs = numbers(1)
    if (xs == null) { return }
    if (grow) { xs.add(3) }
    println("${xs.size}")
    if (grow && xs.size > 2 && xs[2] == 3) { println("grown") }
    if (xs.size > 9 || xs[0] == 1) { println("first") }
    when { grow -> xs.clear()
        xs.size == 2 -> println("two")
        else -> println("other") }
    println("${xs.size}")
}
fun main(): Unit { run(true)
    run(false) }
"#,
        b"3\ngrown\nfirst\n0\n2\nfirst\ntwo\n2\n",
    );
}

/// 循环体与 `while` 条件都读取改写后的容器，`break` 与 `continue` 之后同样如此。
#[test]
fn loops_reread_the_container_after_each_mutation() {
    check(
        r#"fun main(): Unit {
    var xs = numbers(1)
    val ys = numbers(5)
    if (xs == null || ys == null) { return }
    for (y in ys) { xs.add(y)
        println("${xs.size}") }
    while (xs.size < 6) { xs.add(1) }
    while (xs.size > 1 && xs[0] != 5) { xs.removeFirst() }
    println("${xs[0]} ${xs.size}")
    var n = 0
    loop { n += 1
        if (n == 2) { continue }
        xs.add(n)
        if (xs.size > 6) { break } }
    println("${xs.size} ${n}")
    for (i in 0..<2) { for (j in 0..<2) { if (i == j) { xs[0] = i * 10 } else { xs.clear()
        xs.add(7) } } }
    println("${xs[0]} ${xs.size}")
}
"#,
        b"3\n4\n5 4\n7 4\n10 1\n",
    );
}

/// 资源元素：被替换、移出和随容器离开的元素各析构一次，`?` 提前返回也一样。
#[test]
fn mutated_resource_containers_drop_each_element_once() {
    check(
        r#"fun fill(n: Int): Result<Int, String> { var xs = items(1)
    if (xs == null) { return Ok(0) }
    for (i in 0..<n) { xs.add(Res(check(i)? + 10)) }
    return Ok(xs.size) }
fun main(): Unit {
    val short = fill(1)
    println("--")
    val long = fill(4)
    println("--")
    var m = table(1)
    if (m == null) { return }
    m["z"] = Res(3)
    m["k"] = Res(4)
    val taken = m.remove("z")
    if (taken != null) { println("taken ${taken.id}") }
    for ((key, value) in m) { println("${key} ${value.id} ${m.size}") }
}
"#,
        b"drop 10\ndrop 2\ndrop 1\n--\ndrop 12\ndrop 11\ndrop 10\ndrop 2\ndrop 1\n--\ndrop 1\ntaken 3\nk 4 1\ndrop 3\ndrop 4\n",
    );
}

/// 改写之后仍可整体移走，或置空后重新开始。
#[test]
fn a_mutated_container_can_still_be_moved_or_cleared() {
    check(
        r#"fun grow(own source: MutableList<Res>?): MutableList<Res>? { var xs = source
    if (xs == null) { return null }
    xs.add(Res(9))
    return xs }
fun main(): Unit {
    val grown = grow(items(1))
    if (grown != null) { println("${grown.size}") }
    var xs = items(5)
    var round = 0
    while (xs != null) { round += 1
        xs.add(Res(20 + round))
        if (xs.size > 3) { xs = null } }
    println("rounds ${round}")
}
"#,
        b"3\ndrop 22\ndrop 21\ndrop 6\ndrop 5\nrounds 2\ndrop 9\ndrop 2\ndrop 1\n",
    );
}
