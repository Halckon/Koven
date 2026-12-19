//! SPEC-0931：安全调用 `r?.field` 的 Copyable 字段读取（Guide 09 安全调用）。
//! 每个程序在单文件与项目两种入口各跑一次。
use super::assert_both_native_streams;

const USERS: &str = r#"
class User(val name: String, val age: Int, val admin: Boolean)

fun find(flag: Boolean): User? = if (flag) User("ann", 3, true) else null
"#;

/// 非空 edge 读取字段并包成可空，null edge 交付 null；可直接作 Elvis 左侧。
#[test]
fn safe_member_reads_copyable_fields_in_both_entries() {
    let source = format!(
        "{USERS}{}",
        r#"
fun main(): Unit {
    val some = find(true)
    val none = find(false)
    val age = some?.age
    println("${age ?: -1}")
    println("${none?.age ?: -1}")
    val admin = some?.admin
    if (admin == true) { println("admin") }
    if (none?.admin == null) { println("no admin") }
}
"#
    );
    assert_both_native_streams(&source, b"3\n-1\nadmin\nno admin\n", b"");
}

/// receiver 只被判空与借用：`?.` 之后仍可再次读取与判空，循环中重复求值也不移出。
#[test]
fn safe_member_leaves_the_receiver_usable_in_both_entries() {
    let source = format!(
        "{USERS}{}",
        r#"
fun main(): Unit {
    val some = find(true)
    var total = 0
    var round = 0
    while (round < 3) {
        total = total + (some?.age ?: 0)
        round = round + 1
    }
    println("${total}")
    if (some != null) { println(some.name) }
}
"#
    );
    assert_both_native_streams(&source, b"9\nann\n", b"");
}

/// 借用形参 receiver 只在其 loan 上判空与读取，不移出调用方的 owner；调用方之后仍可使用。
#[test]
fn safe_member_reads_through_a_borrowed_parameter_in_both_entries() {
    let source = format!(
        "{USERS}{}",
        r#"
fun ageOrNull(u: User?): Int? = u?.age

fun describe(u: User?): Int {
    val age = u?.age
    return age ?: -1
}

fun main(): Unit {
    val some = find(true)
    val present = ageOrNull(some)
    val absent = ageOrNull(null)
    println("${present ?: -1}")
    println("${absent ?: -1}")
    println("${describe(some)}")
    println("${describe(find(false))}")
    if (some != null) { println(some.name) }
}
"#
    );
    assert_both_native_streams(&source, b"3\n-1\n3\n-1\nann\n", b"");
}

/// 不可空 receiver（owned 局部与借用形参）按 Kotlin 准入：总是读取字段并包成可空，receiver 仍可用。
#[test]
fn safe_member_reads_through_a_non_null_receiver_in_both_entries() {
    let source = format!(
        "{USERS}{}",
        r#"
fun ageOf(u: User): Int? = u?.age

fun main(): Unit {
    val user = User("bob", 7, false)
    val direct = user?.age
    println("${direct ?: -1}")
    val borrowed = ageOf(user)
    println("${borrowed ?: -1}")
    println(user.name)
}
"#
    );
    assert_both_native_streams(&source, b"7\n7\nbob\n", b"");
}

/// value class receiver 走内联聚合的字段借用；Map 查询结果的可空表示（`$map.result`）也经同一判空汇合。
#[test]
fn safe_member_reads_value_class_and_map_lookup_receivers_in_both_entries() {
    let source = r#"
value class P(val x: Int)

fun find(flag: Boolean): P? = if (flag) P(4) else null

fun px(p: P): Int? = p?.x

fun main(): Unit {
    val some = find(true)
    val none = find(false)
    println("${some?.x ?: -1}")
    println("${none?.x ?: -1}")
    val own = P(9)
    val direct = own?.x
    val borrowed = px(own)
    println("${direct ?: -1}")
    println("${borrowed ?: -1}")
    var table = mutableMapOf<String, P>()
    table["a"] = P(1)
    val hit = table["a"]
    val miss = table["b"]
    println("${hit?.x ?: -1}")
    println("${miss?.x ?: -1}")
}
"#;
    assert_both_native_streams(source, b"4\n-1\n9\n9\n1\n-1\n", b"");
}

/// 安全方法调用：Copyable / String / 已有可空 / Unit 返回值、具名与借用形参及不可空 receiver、
/// Elvis 组合（`u?.score() ?: 0`、`u?.greet() ?: "guest"`）。
#[test]
fn safe_method_calls_return_copyable_owned_nullable_and_unit_in_both_entries() {
    let source = r#"
class User(val name: String, val age: Int) {
    fun score(bonus: Int): Int = this.age + bonus
    fun greet(prefix: String): String = prefix + ":" + this.name
    fun maybeDouble(): Int? = if (this.age > 0) this.age * 2 else null
    fun announce(): Unit { println("hi ${this.name}") }
}

fun find(flag: Boolean): User? = if (flag) User("ann", 5) else null

fun scoreOf(u: User?): Int = u?.score(3) ?: -1
fun greetOf(u: User?): String = u?.greet("hello") ?: "guest"

fun main(): Unit {
    val some = find(true)
    val none = find(false)
    println("${some?.score(2) ?: -1}")
    println("${none?.score(2) ?: -1}")
    println("${scoreOf(some)}")
    println("${scoreOf(none)}")
    println(greetOf(some))
    println(greetOf(none))
    val greeting = some?.greet("hey") ?: "fallback"
    println(greeting)
    val fallback = none?.greet("hey") ?: "fallback"
    println(fallback)
    println("${some?.maybeDouble() ?: -1}")
    println("${none?.maybeDouble() ?: -1}")
    val u1 = some?.announce()
    val u2 = none?.announce()
    if (u1 != null) { println("announced") }
    if (u2 == null) { println("skipped") }
    val solid = User("bob", 4)
    println("${solid?.score(1) ?: -1}")
    if (some != null) { println(some.name) }
}
"#;
    assert_both_native_streams(
        source,
        b"7\n-1\n8\n-1\nhello:ann\nguest\nhey:ann\nfallback\n10\n-1\nhi ann\nannounced\nskipped\n5\nann\n",
        b"",
    );
}

/// 短路求值：receiver 为 null 时不求值实参（含副作用与 error()），且实参中的借用具名局部
/// 在非空/空两条路径上均保持平衡析构。
#[test]
fn safe_method_call_short_circuits_arguments_when_null_in_both_entries() {
    let source = r#"
class Tag(val id: Int) { deinit() { println("drop tag ${this.id}") } }
class Worker(val base: Int) {
    fun compute(x: Int): Int = this.base + x
    fun inspect(t: Tag): Int = this.base + t.id
}

fun sideEffect(): Int {
    println("arg evaluated")
    return 10
}

fun boom(): Int = error("should not run")

fun main(): Unit {
    val none: Worker? = null
    val some: Worker? = Worker(5)
    println("${none?.compute(sideEffect()) ?: -1}")
    println("${none?.compute(boom()) ?: -2}")
    println("${some?.compute(sideEffect()) ?: -1}")
    val tag = Tag(7)
    println("${none?.inspect(tag) ?: -3}")
    println("${some?.inspect(tag) ?: -3}")
    println("${none?.inspect(Tag(9)) ?: -4}")
    println("${some?.inspect(Tag(8)) ?: -4}")
}
"#;
    assert_both_native_streams(
        source,
        b"-1\n-2\narg evaluated\n15\n-3\n12\n-4\ndrop tag 8\n13\ndrop tag 7\n",
        b"",
    );
}

/// 链式 `?.` 与临时 receiver：`a?.next()?.age`、`a?.next()?.greet()`、`make()?.greet()`，
/// 验证各中间临时值析构恰好一次。
#[test]
fn safe_method_call_chaining_and_temporaries_drop_once_in_both_entries() {
    let source = r#"
class Node(val id: Int, val hasNext: Boolean) {
    deinit() { println("drop ${this.id}") }
    fun next(): Node? = if (this.hasNext) Node(this.id + 1, false) else null
    fun label(): String = "n${this.id}"
}

fun make(id: Int, hasNext: Boolean): Node? = if (id > 0) Node(id, hasNext) else null

fun main(): Unit {
    val a = Node(1, true)
    println("${a?.next()?.id ?: -1}")
    val b = Node(2, false)
    println("${b?.next()?.id ?: -1}")
    val lbl = a?.next()?.label() ?: "none"
    println(lbl)
    val miss = b?.next()?.label() ?: "none"
    println(miss)
    val tmp = make(10, true)?.next()?.id
    println("${tmp ?: -1}")
    val tmpNone = make(0, true)?.next()?.id
    println("${tmpNone ?: -1}")
    println("done")
}
"#;
    assert_both_native_streams(
        source,
        b"drop 2\n2\n-1\ndrop 2\nn2\nnone\ndrop 10\ndrop 11\n11\n-1\ndone\ndrop 2\ndrop 1\n",
        b"",
    );
}
