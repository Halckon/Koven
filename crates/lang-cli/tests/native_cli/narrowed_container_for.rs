//! SPEC-1367：判空后的容器可以直接遍历；可空容器持有资源元素时逐个析构一次。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun res(id: Int): Res? { if (id > 0) { return Res(id) }
    return null }
fun numbers(first: Int): MutableList<Int>? { if (first > 0) { return mutableListOf(first, first + 1) }
    return null }
fun items(first: Int): List<Res>? { if (first > 0) { return listOf(Res(first), Res(first + 1)) }
    return null }
fun words(present: Boolean): List<String>? { if (present) { return listOf("a", "b" + "c") }
    return null }
fun ages(age: Int): Map<String, Int>? { if (age > 0) { return mapOf("k" to age, "j" to 9) }
    return null }
fun check(n: Int): Result<Int, String> { if (n == 2) { return Err("two") }
    return Ok(n) }
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok ${r.success}")
    is Err -> println(r.error) } }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 遍历只借用来源：循环之后容器仍可读取，出口才析构元素。
#[test]
fn narrowed_containers_are_iterated_without_moving() {
    check(
        r#"fun borrowed(xs: List<Res>?): Int { var sum = 0
    if (xs != null) { for (x in xs) { sum += x.id } }
    return sum }
fun main(): Unit {
    val xs = numbers(1)
    val rs = items(3)
    if (xs == null || rs == null) { return }
    for (x in xs) { for (r in rs) { if (r.id == 4) { continue }
        println("${x} ${r.id}") } }
    for (x in xs) { if (x == 2) { break }
        println("${x}") }
    println("${xs.size} ${rs.size}")
    println("${borrowed(null)} ${borrowed(listOf(Res(7)))}")
}
"#,
        b"1 3\n2 3\n1\n2 2\ndrop 7\n0 7\ndrop 4\ndrop 3\n",
    );
}

/// 循环体内提前返回：元素与来源的借用先归还，再归还判空视图，最后析构容器。
#[test]
fn returning_from_a_narrowed_loop_releases_loans_before_the_owner() {
    check(
        r#"fun find(own xs: List<Res>?, own ys: List<Int>?): Int { if (xs == null || ys == null) { return 0 }
    for (x in xs) { for (y in ys) { if (x.id == y) { return x.id * 10 } } }
    return 9 }
fun match(xs: List<Res>?, own other: Res?): Int { if (xs == null) { return 0 }
    for (x in xs) { if (other != null && other.id == x.id) { return other.id } }
    return xs.size + 40 }
fun main(): Unit {
    println("${find(items(1), listOf(2))}")
    println("${find(items(5), listOf(2))}")
    println("${find(items(7), null)}")
    val kept = items(3)
    println("${match(kept, res(4))}")
    println("${match(kept, null)}")
}
"#,
        b"drop 2\ndrop 1\n20\ndrop 6\ndrop 5\n9\ndrop 8\ndrop 7\n0\ndrop 4\n4\n42\ndrop 4\ndrop 3\n",
    );
}

/// `?` 的失败边与 `return` 走同一套清理；成功边继续使用视图。
#[test]
fn propagation_inside_a_narrowed_loop_keeps_the_success_path_borrowed() {
    check(
        r#"fun all(own xs: List<Res>?): Result<Int, String> { if (xs == null) { return Ok(0) }
    var sum = 0
    for (x in xs) { sum += check(x.id)? }
    return Ok(sum + xs.size) }
fun values(m: Map<String, Int>?): Result<Int, String> { if (m == null) { return Ok(0) }
    for ((key, value) in m) { val n = check(value)?
        println("${key} ${n}") }
    return Ok(m.size) }
fun main(): Unit {
    show(all(items(1)))
    show(all(items(3)))
    show(all(null))
    val good = ages(5)
    show(values(good))
    show(values(ages(2)))
}
"#,
        b"drop 2\ndrop 1\ntwo\ndrop 4\ndrop 3\nok 9\nok 0\nk 5\nj 9\nok 2\ntwo\n",
    );
}

/// 判空后的 `Map` 可以遍历、按键读取并在循环内返回，借用形参同样如此。
#[test]
fn narrowed_maps_are_read_through_the_guard() {
    check(
        r#"fun first(limit: Int): Int { val m = ages(1)
    if (m == null) { return 0 }
    for ((key, value) in m) { if (value > limit) { return value } }
    return m.size }
fun read(m: Map<String, Int>?): Int { if (m == null) { return -1 }
    return (m["k"] ?: 0) + m.size }
fun main(): Unit { val m = ages(6)
    println("${first(3)} ${first(20)} ${read(m)} ${read(null)}")
}
"#,
        b"9 2 8 -1\n",
    );
}

/// 判空后的元素可以作为借用实参；可空容器被改写或置空时旧元素各析构一次。
#[test]
fn nullable_resource_containers_drop_their_elements_once() {
    check(
        r#"fun name(text: String): Unit { println(text) }
fun twice(n: Int): Int { return n * 2 }
fun main(): Unit {
    val ws = words(true)
    val xs = numbers(4)
    if (ws == null || xs == null) { return }
    name(ws[1])
    println("${twice(xs[1])}")
    var rs = items(1)
    rs = items(3)
    rs = null
    println("cleared")
}
"#,
        b"bc\n10\ndrop 2\ndrop 1\ndrop 4\ndrop 3\ncleared\n",
    );
}

/// 函数里有 `while` 时，遍历判空后的来源不得退回只支持非空来源的旧路线。
#[test]
fn an_unrelated_while_does_not_disable_the_iteration() {
    assert_both_native_entries(
        r#"class Token(val id: Int) { deinit() { println("free ${this.id}") } }
fun tokens(size: Int): List<Token>? { if (size == 0) { return null }
    return listOf(Token(2), Token(3)) }
fun total(own xs: List<Token>?): Int { var i = 0
    if (xs == null) { return 0 }
    for (x in xs) { i += x.id }
    while (i < 9) { i += 1 }
    return i }
fun nested(xs: List<Int>?): Int { var i = 0
    if (xs == null) { return 0 }
    while (i < 5) { for (x in xs) { i += x } }
    return i }
fun main(): Unit {
    println("${total(tokens(2))} ${total(tokens(0))}")
    println("${nested(listOf(1, 2))} ${nested(null)}")
}
"#,
        b"free 3\nfree 2\n9 0\n6 0\n",
    );
}

/// 借用的 `Map?` 可以只判空而不读取内容。
#[test]
fn a_borrowed_nullable_map_can_be_tested_alone() {
    assert_both_native_entries(
        r#"fun missing(m: Map<Int, Int>?): Boolean { return m == null }
fun score(m: Map<Int, Int>?, n: Map<Int, Int>?): Int { if (m == null || n == null) { return 1 }
    return 0 }
fun main(): Unit {
    println("${missing(mapOf(1 to 2))} ${missing(null)}")
    println("${score(mapOf(1 to 2), mapOf(3 to 4))} ${score(mapOf(1 to 2), null)}")
}
"#,
        b"false true\n0 1\n",
    );
}
