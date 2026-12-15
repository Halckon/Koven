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
