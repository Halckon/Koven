//! SPEC-1365：判空后的自有局部与 `own` 形参可以按值整体移走。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
class Pair(val first: Res, val second: Res)
class Slot(var item: Res?)
class Named(var name: String)
fun text(present: Boolean): String? { if (present) { return "a" + "b" }
    return null }
fun res(id: Int): Res? { if (id > 0) { return Res(id) }
    return null }
fun list(first: Int): MutableList<Int>? { if (first > 0) { return mutableListOf(first, 2) }
    return null }
fun number(value: Int): Int? { if (value > 0) { return value }
    return null }
fun take(own item: Res): Unit { println("take ${item.id}") }
fun takeWith(own item: Res, n: Int): Unit { println("take ${item.id} with ${n}") }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 返回移走的值不会在函数出口再析构一次；空值路径没有可析构的载荷。
#[test]
fn returned_narrowed_owner_leaves_the_function_once() {
    check(
        r#"fun orElse(own item: Res?): Res { if (item == null) { return Res(9) }
    return item }
fun local(id: Int): Res { val item = res(id)
    if (item == null) { return Res(8) }
    return (item) }
fun numbers(first: Int): MutableList<Int> { val xs = list(first)
    if (xs == null) { return mutableListOf(7) }
    return xs }
fun wrapped(id: Int): Result<Res, String> { val item = res(id)
    if (item == null) { return Err("none") }
    return Ok(item) }
fun show(id: Int): Unit { val r = wrapped(id)
    when (r) { is Ok -> println("ok ${r.success.id}")
        is Err -> println(r.error) } }
fun main(): Unit {
    val a = orElse(res(1))
    val b = orElse(null)
    val c = local(2)
    println("${a.id} ${b.id} ${c.id}")
    println("${numbers(4).size} ${numbers(0).size}")
    show(5)
    show(0)
}
"#,
        b"1 9 2\n2 1\nok 5\ndrop 5\nnone\ndrop 2\ndrop 9\ndrop 1\n",
    );
}

/// 新绑定接管所有权；原变量重新赋值后只析构新值。
#[test]
fn narrowed_owner_moves_into_a_new_binding() {
    check(
        r#"fun main(): Unit {
    val s = text(true)
    val xs = list(1)
    var item = res(1)
    if (s == null || xs == null || item == null) { return }
    println("${s} ${xs.size}")
    val moved = s
    println(moved + "c")
    var grown = xs
    grown.add(3)
    println("${grown.size}")
    var held = item
    item = Res(5)
    held = Res(2)
    println("held ${held.id}")
    val again: Res? = held
    println("again ${again?.id ?: 0}")
}
"#,
        b"ab 2\nabc\n3\ndrop 1\nheld 2\nagain 2\ndrop 2\ndrop 5\n",
    );
}

/// 构造、容器与赋值接管所有权；被替换的旧值先析构。
#[test]
fn narrowed_owner_moves_into_storage() {
    check(
        r#"fun main(): Unit {
    val a = res(1)
    val b = res(2)
    val c = res(3)
    val d = res(4)
    val s = text(true)
    val e = text(true)
    val slot = Slot(Res(7))
    val named = Named("old")
    var names = mutableListOf("q")
    if (a == null || b == null || c == null || d == null || s == null || e == null) { return }
    val pair = Pair(b, a)
    println("${pair.first.id}${pair.second.id}")
    slot.item = c
    println("slot ${slot.item?.id ?: 0}")
    val shared = Rc(d)
    println("rc ${shared.value.id}")
    named.name = s
    names[0] = e
    names.add(named.name + "!")
    println(names[0])
    println(names[1])
}
"#,
        b"21\ndrop 7\nslot 3\nrc 4\nab\nab!\ndrop 4\ndrop 1\ndrop 2\ndrop 3\n",
    );
}

/// 值已移出后，后续实参提前退出时由调用方析构，且只析构一次。
#[test]
fn moved_owner_is_dropped_when_a_later_operand_exits() {
    check(
        r#"fun call(id: Int, n: Int): Unit { val item = res(id)
    if (item == null) { return }
    takeWith(item, number(n) ?: return)
    println("called") }
fun build(id: Int, other: Int): Unit { val item = res(id)
    if (item == null) { return }
    val pair = Pair(item, res(other) ?: return)
    println("${pair.first.id}${pair.second.id}") }
fun items(id: Int, other: Int): Unit { val item = res(id)
    if (item == null) { return }
    val xs = listOf(item, res(other) ?: return)
    println("${xs.size}") }
fun main(): Unit {
    call(1, 2)
    call(3, 0)
    build(4, 5)
    build(6, 0)
    items(7, 8)
    items(9, 0)
}
"#,
        b"take 1 with 2\ndrop 1\ncalled\ndrop 3\n45\ndrop 5\ndrop 4\ndrop 6\n2\ndrop 8\ndrop 7\ndrop 9\n",
    );
}

/// 循环每轮的所有者各自移走；`continue` 与 `break` 路径不多析构。
#[test]
fn narrowed_owner_moves_once_per_iteration() {
    check(
        r#"fun main(): Unit {
    var kept: MutableList<Res> = mutableListOf()
    for (i in 0..<3) {
        val item = res(i)
        if (item == null) { continue }
        kept.add(item)
    }
    println("kept ${kept.size}")
    var i = 4
    while (true) {
        val item = res(i)
        i += 1
        if (item == null) { continue }
        val held = item
        if (held.id == 5) { break }
        take(held)
    }
    println("end")
}
"#,
        b"kept 2\ntake 4\ndrop 4\ndrop 5\nend\ndrop 2\ndrop 1\n",
    );
}

/// `own fun` 接管判空后的接收者：每条路径析构一次，空值路径不调用。
#[test]
fn an_own_method_consumes_the_narrowed_receiver_once() {
    check(
        r#"class Job(val id: Int) { deinit() { println("end ${this.id}") }
    own fun run(): Int { return this.id * 10 }
    own fun with(own item: Res, n: Int): Int { return this.id + item.id + n } }
class Note(val text: String) { own fun open(): String { return this.text.clone() } }
fun job(id: Int): Job? { if (id == 0) { return null }
    return Job(id) }
fun note(id: Int): Note? { if (id == 0) { return null }
    return Note("n${id}") }
fun early(own j: Job?): Int { if (j == null) { return -1 }
    return j.run() }
fun local(id: Int): Int { val j = job(id)
    if (j != null) { return (j).with(Res(5), 1) }
    return -2 }
fun main(): Unit {
    println("${early(job(1))}")
    println("${early(null)}")
    println("${local(2)}")
    println("${local(0)}")
    val n = note(3)
    if (n == null) { return }
    println(n.open())
    println("done")
}
"#,
        b"end 1\n10\n-1\ndrop 5\nend 2\n8\n-2\nn3\ndone\n",
    );
}
