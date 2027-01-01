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

/// 普通类字段是 receiver 时只借用，不能在判空时移出，或在读取后提前析构。
#[test]
fn safe_member_borrows_a_class_field_until_the_read_finishes() {
    let source = r#"
class User(val score: Int) {
    fun read(): Int = this.score
    deinit() { println("drop ${this.score}") }
}
class Holder(val user: User?)
class Session(val holder: Holder)

fun points(h: Holder): Int = h.user?.score ?: -1
fun main() {
    val some = Holder(User(7))
    val none = Holder(null)
    println("${points(some)}")
    println("${points(none)}")
    println("${(some.user)?.score ?: -1}")
    println("${none.user?.score ?: -1}")
    println("${some.user?.read() ?: -1}")
    val session = Session(Holder(User(8)))
    println("${session.holder.user?.score ?: -1}")
    println("done")
}
"#;
    assert_both_native_streams(source, b"7\n-1\n7\n-1\n7\n8\ndone\ndrop 8\ndrop 7\n", b"");
}

/// 安全读取临时父对象的字段时，保留父对象到读取完成。空字段没有子对象要析构。
#[test]
fn safe_member_keeps_a_temporary_parent_until_the_projected_read_finishes() {
    let source = r#"
class User(val score: Int) { deinit() { println("user ${this.score}") } }
class Holder(val user: User?) { deinit() { println("holder") } }
fun make(n: Int): Holder {
    println("make ${n}")
    if (n == 0) { return Holder(null) }
    return Holder(User(n))
}
fun points(n: Int): Int? = make(n).user?.score
fun main() {
    val first = points(7)
    println("${first ?: -1}")
    println("${make(0).user?.score ?: -1}")
    val last = Holder(User(9)).user?.score ?: -1
    println("${last}")
}
"#;
    assert_both_native_streams(
        source,
        b"make 7\nholder\nuser 7\n7\nmake 0\nholder\n-1\nholder\nuser 9\n9\n",
        b"",
    );
}

/// 每轮都先结束多级字段借用并清理临时根，再按需执行 Elvis 右侧。
#[test]
fn safe_member_releases_a_grouped_temporary_root_before_each_fallback() {
    let source = r#"
class User(val score: Int?) { deinit() { println("user") } }
class Holder(val user: User?) { deinit() { println("holder") } }
class Session(val holder: Holder) { deinit() { println("session") } }
class Solid(val user: User) { deinit() { println("solid") } }
fun open(n: Int): Session {
    println("open ${n}")
    if (n == 0) { return Session(Holder(null)) }
    return Session(Holder(User(0)))
}
fun fallback(): Int { println("fallback"); return -1 }
fun main() {
    var i = 0
    while (i < 2) {
        val score = (((open(i)).holder).user)?.score ?: fallback()
        println("${score}")
        i = i + 1
    }
    println("${Solid(User(null)).user?.score ?: -2}")
}
"#;
    assert_both_native_streams(
        source,
        b"open 0\nsession\nholder\nfallback\n-1\nopen 1\nsession\nholder\nuser\n0\nsolid\nuser\n-2\n",
        b"",
    );
}

/// 父对象清理后，分组不能再被视作另一个存活 owner 而阻断后续 MoveOnly Elvis。
#[test]
fn safe_member_retires_temporary_parent_groups_before_a_later_owned_elvis() {
    let source = r#"
class User(val score: Int)
class Holder(val user: User?)
fun make(): Holder = Holder(User(9))
fun missing(): User? = null
fun main() {
    val score = ((make()).user)?.score ?: 0
    val later = missing() ?: User(10)
    println("${score} ${later.score}")
}
"#;
    assert_both_native_streams(source, b"9 10\n", b"");
}

/// 不可空的字段 receiver 直接借用读取；成员自身的空值无须再包一层。
#[test]
fn safe_member_preserves_a_nullable_leaf_on_a_non_null_class_field() {
    let source = r#"
class User(val score: Int?) {
    deinit() { println("drop") }
}
class Holder(val user: User)
fun points(h: Holder): Int? = h.user?.score
fun main() {
    val some = Holder(User(0))
    val none = Holder(User(null))
    val a = points(some)
    val b = points(none)
    println("${a ?: -1}")
    println("${b ?: -1}")
    println("${some.user?.score ?: -1}")
}
"#;
    assert_both_native_streams(source, b"0\n-1\n0\ndrop\ndrop\n", b"");
}

/// 左侧调用完成后共享借用已归还。保留 0，且只在空边调用一次备用函数。
#[test]
fn safe_member_call_result_joins_after_borrowing_a_named_class() {
    let source = r#"
class User(val score: Int?)
class Holder(val user: User?) {
    deinit() { println("drop") }
}
fun points(h: Holder): Int? {
    println("read")
    return h.user?.score
}
fun fallback(): Int {
    println("miss")
    return -1
}
fun main() {
    val some = Holder(User(0))
    val none = Holder(User(null))
    println("${points(some) ?: fallback()}")
    println("${points(none) ?: fallback()}")
    println("${points((some)) ?: -1}")
    println("${points(h = some) ?: -1}")
}
"#;
    assert_both_native_streams(
        source,
        b"read\n0\nread\nmiss\n-1\nread\n0\nread\n0\ndrop\ndrop\n",
        b"",
    );
}

/// 隐式与显式 this 指向同一字段。借用在汇合处结束，之后可以替换字段并立即回收旧值。
#[test]
fn safe_member_reads_implicit_fields_and_releases_the_loan_before_replacement() {
    let source = r#"
class User(val score: Int) {
    deinit() { println("drop ${this.score}") }
}
class Holder(var user: User?) {
    fun implicit(): Int = user?.score ?: -1
    fun explicit(): Int = this.user?.score ?: -1
}
fun main() {
    var h = Holder(User(7))
    println("${h.implicit()}")
    h.user = null
    println("${h.implicit()}")
    h.user = User(8)
    println("${h.explicit()}")
    println("${h.user?.score ?: -1}")
}
"#;
    assert_both_native_streams(source, b"7\ndrop 7\n-1\n8\n8\ndrop 8\n", b"");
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

/// 链式 Copyable 值类 `a?.b?.c`、字段投影 receiver `holder.inner?.x`、智能窄化后 `u?.age`、
/// 以及非标量 Copyable（value class / enum）的 `?.` 与 Elvis 构造回退组合。
#[test]
fn safe_member_chained_value_class_and_smart_cast_in_both_entries() {
    let source = r#"
enum class Color { Red, Blue }
value class Inner(val x: Int)
value class Outer(val inner: Inner?, val direct: Inner, val color: Color)
class Boxed(val outer: Outer?, val tag: Int) {
    fun getInner(): Inner? = this.outer?.inner
}

fun makeBox(flag: Boolean, withInner: Boolean): Boxed? {
    if (!flag) { return null }
    val inner: Inner? = if (withInner) Inner(42) else null
    return Boxed(Outer(inner, Inner(7), Color.Blue), 99)
}

fun main(): Unit {
    val full = makeBox(true, true)
    val noInner = makeBox(true, false)
    val none = makeBox(false, false)
    println("${full?.outer?.inner?.x ?: -1}")
    println("${noInner?.outer?.inner?.x ?: -1}")
    println("${none?.outer?.inner?.x ?: -1}")
    println("${full?.outer?.direct?.x ?: -1}")
    val solid = Boxed(Outer(Inner(5), Inner(6), Color.Red), 11)
    println("${solid.outer?.inner?.x ?: -1}")
    val fallbackPt = none?.getInner() ?: Inner(0)
    println("${fallbackPt.x}")
    val presentPt = full?.getInner() ?: Inner(0)
    println("${presentPt.x}")
    val col = none?.outer?.color ?: Color.Red
    val colCode = when (col) {
        Color.Red -> 1
        Color.Blue -> 2
    }
    println("${colCode}")
    if (full != null) {
        println("${full?.tag ?: -1}")
        val o = full.outer
        if (o != null) {
            println("${o?.direct?.x ?: -1}")
        }
    }
}
"#;
    assert_both_native_streams(source, b"42\n-1\n-1\n7\n5\n0\n42\n1\n99\n7\n", b"");
}

/// 任意 Copyable 可空左侧搭配发散右侧（`return` / `break` / `continue`），
/// 验证提前返回路径与正常路径的 MoveOnly 局部析构均保持平衡。
#[test]
fn copyable_diverging_elvis_with_return_break_continue_in_both_entries() {
    let source = r#"
value class PairInt(val a: Int, val b: Int)
class Item(val id: Int, val value: Int) {
    deinit() { println("drop ${this.id}") }
    fun read(): Int? = if (this.value >= 0) this.value else null
}

fun extractOrReturn(flag: Boolean): Int {
    val item: Item? = if (flag) Item(1, 20) else null
    val v = item?.value ?: return -1
    return v + 1
}

fun pairOrReturn(flag: Boolean): PairInt {
    val p: PairInt? = if (flag) PairInt(3, 4) else null
    val ok = p ?: return PairInt(-1, -1)
    return ok
}

fun main(): Unit {
    println("${extractOrReturn(true)}")
    println("${extractOrReturn(false)}")
    val p1 = pairOrReturn(true)
    val p2 = pairOrReturn(false)
    println("${p1.a},${p1.b};${p2.a},${p2.b}")
    var sum = 0
    var i = 0
    while (i < 4) {
        val cur = Item(10 + i, if (i == 1) -1 else i * 10)
        i = i + 1
        val x = cur?.read() ?: continue
        sum = sum + x
    }
    println("sum=${sum}")
    var stopped = 0
    var j = 0
    while (j < 4) {
        val cur: Item? = if (j == 2) null else Item(20 + j, j + 1)
        j = j + 1
        val x = cur?.value ?: break
        stopped = stopped + x
    }
    println("stopped=${stopped}")
}
"#;
    assert_both_native_streams(
        source,
        b"drop 1\n21\n-1\n3,4;-1,-1\ndrop 10\ndrop 11\ndrop 12\ndrop 13\nsum=50\ndrop 20\ndrop 21\nstopped=3\n",
        b"",
    );
}

/// `String?` 上的受信任扩展方法安全调用与 Elvis 组合（`trim`、`startsWith`）。
#[test]
fn safe_method_call_on_nullable_string_extensions_in_both_entries() {
    let source = r#"
import koven.text.*

fun pick(flag: Boolean): String? = if (flag) "  koven  " else null

fun main(): Unit {
    val some = pick(true)
    val none = pick(false)
    val t1 = some?.trim() ?: "empty"
    val t2 = none?.trim() ?: "empty"
    println(t1)
    println(t2)
    val b1 = some?.startsWith("  ko") ?: false
    val b2 = none?.startsWith("  ko") ?: false
    if (b1) { println("yes") }
    if (!b2) { println("no") }
}
"#;
    assert_both_native_streams(source, b"koven\nempty\nyes\nno\n", b"");
}

/// 可信扩展属性安全调用（`koven.math.absoluteValue` / `sign`）与 Elvis 及 smart-cast 接收者组合。
#[test]
fn safe_extension_property_with_elvis_and_smart_cast_in_both_entries() {
    let source = r#"
import koven.math.*

fun pickInt(flag: Boolean): Int? = if (flag) -7 else null

fun main(): Unit {
    val some = pickInt(true)
    val none = pickInt(false)
    println("${some?.absoluteValue ?: 0}")
    println("${none?.absoluteValue ?: 0}")
    println("${some?.sign ?: 99}")
    println("${none?.sign ?: 99}")
    if (some != null) {
        println("${some?.absoluteValue ?: 0}")
    }
}
"#;
    assert_both_native_streams(source, b"7\n0\n-1\n99\n7\n", b"");
}

/// 类方法与泛型函数内部对安全方法调用结果使用 owned MoveOnly Elvis（`String?` 与泛型类 `Boxed<Int>?`）。
#[test]
fn owned_safe_call_elvis_inside_methods_and_generics_in_both_entries() {
    let source = r#"
class Entry(val id: Int, val title: String) {
    deinit() { println("drop entry ${this.id}") }
    fun label(): String = "e:${this.title}"
}

class Holder(val entry: Entry?) {
    fun describe(): String {
        val text = this.entry?.label() ?: "none"
        return "[" + text + "]"
    }
}

class Wrapper<T : Copyable>(val value: T) {
    fun copyTag(): Wrapper<T> = Wrapper(this.value)
}

fun <T : Copyable> unwrapOrDefault(w: Wrapper<T>?, fallback: T): T {
    val next = w?.copyTag() ?: Wrapper(fallback)
    return next.value
}

fun main(): Unit {
    val h1 = Holder(Entry(1, "ok"))
    val h2 = Holder(null)
    println(h1.describe())
    println(h2.describe())
    val w1: Wrapper<Int>? = Wrapper(12)
    val w2: Wrapper<Int>? = null
    println("${unwrapOrDefault(w1, 99)}")
    println("${unwrapOrDefault(w2, 99)}")
}
"#;
    assert_both_native_streams(source, b"[e:ok]\n[none]\n12\n99\ndrop entry 1\n", b"");
}

/// 自有 MoveOnly 调用临时值搭配发散右侧（`return`、`continue`、`break`），验证空边与非空边析构平衡。
#[test]
fn owned_call_temporary_diverging_elvis_in_both_entries() {
    let source = r#"
class User(val id: Int, val name: String) {
    deinit() { println("drop user ${this.id}") }
    fun label(): String = "u:" + this.name
    fun child(): User? = if (this.id > 0) User(this.id * 10, "c-" + this.name) else null
}

fun greetOrReturn(u: User?): String {
    val label = u?.label() ?: return "guest"
    return "hi " + label
}

fun childNameOrReturn(u: User?): String {
    val c = u?.child() ?: return "no-child"
    return c.label()
}

fun main(): Unit {
    val u1 = User(1, "ann")
    val u0 = User(0, "zero")
    val none: User? = null
    println(greetOrReturn(u1))
    println(greetOrReturn(none))
    println(childNameOrReturn(u1))
    println(childNameOrReturn(u0))
    println(childNameOrReturn(none))
    var count = 0
    var i = 0
    while (i < 3) {
        val cur: User? = if (i == 1) null else User(20 + i, "ok")
        i = i + 1
        val lbl = cur?.label() ?: continue
        if (lbl == "u:ok") { count = count + 1 }
    }
    println("count=${count}")
}
"#;
    assert_both_native_streams(
        source,
        b"hi u:ann\nguest\ndrop user 10\nu:c-ann\nno-child\nno-child\ndrop user 20\ndrop user 22\ncount=2\ndrop user 0\ndrop user 1\n",
        b"",
    );
}

/// 可空外层值类标注下构造含可空内层字段的值类时，不把外层可空预期泄漏给内层 null 实参。
#[test]
fn nullable_value_class_annotation_preserves_inner_null_argument_type() {
    let source = r#"
value class Inner(val v: Int)
value class Outer(val inner: Inner?)

fun main(): Unit {
    val o1: Outer? = null
    val o2: Outer? = Outer(null)
    val o3: Outer? = Outer(Inner(7))
    println("${o1?.inner?.v ?: -1}")
    println("${o2?.inner?.v ?: -2}")
    println("${o3?.inner?.v ?: -3}")
}
"#;
    assert_both_native_streams(source, b"-1\n-2\n7\n", b"");
}

/// 可空与非空 Copyable 值类形参（按值传递）作为安全成员链 receiver。
#[test]
fn safe_member_reads_nullable_copyable_value_class_parameter() {
    let source = r#"
value class Inner(val v: Int)
value class Outer(val inner: Inner?)

fun readOpt(o: Outer?): Int? = o?.inner?.v
fun readNonNull(o: Outer): Int? = o?.inner?.v

fun main(): Unit {
    val o1: Outer? = null
    val o2: Outer? = Outer(null)
    val o3: Outer? = Outer(Inner(11))
    val r1 = readOpt(o1)
    val r2 = readOpt(o2)
    val r3 = readOpt(o3)
    val r4 = readNonNull(Outer(null))
    val r5 = readNonNull(Outer(Inner(13)))
    println("${r1 ?: -1}")
    println("${r2 ?: -2}")
    println("${r3 ?: -3}")
    println("${r4 ?: -4}")
    println("${r5 ?: -5}")
}
"#;
    assert_both_native_streams(source, b"-1\n-2\n11\n-4\n13\n", b"");
}

#[test]
fn copyable_value_class_parameter_safe_member_runs_on_both_entries() {
    let source = r#"
value class Point(val x: Int, val y: Int)
value class Outer(val inner: Point?)

fun borrowX(p: Point?): Int = p?.x ?: -1
fun valueY(own p: Point?): Int = p?.y ?: -2
fun inoutX(inout p: Point?): Int {
    val first = p?.x ?: -3
    p = Point(first + 10, 0)
    return p?.x ?: -4
}
fun chainX(o: Outer?): Int = o?.inner?.x ?: -5
fun nonNullInout(inout p: Point): Int = p?.y ?: -6

fun main(): Unit {
    val p: Point? = Point(7, 9)
    val none: Point? = null
    println("${borrowX(p)} ${borrowX(none)}")
    println("${valueY(p)} ${valueY(none)}")
    var mp: Point? = null
    val updated = inoutX(&mp)
    println("${updated} ${borrowX(mp)}")
    var np = Point(1, 42)
    println("${nonNullInout(&np)}")
    val o1: Outer? = Outer(Point(11, 22))
    val o2: Outer? = Outer(none)
    val o3: Outer? = null
    println("${chainX(o1)} ${chainX(o2)} ${chainX(o3)}")
}
"#;
    assert_both_native_streams(
        source,
        b"7 -1
9 -2
7 7
42
11 -5 -5
",
        b"",
    );
}

#[test]
fn constructor_null_literal_arguments_run_on_both_entries() {
    let source = r#"
value class Point(val x: Int, val y: Int)
value class Outer(val inner: Point?)
class Holder(val inner: Point?, val tag: String?)
enum class Opt { Some(tag: String?, p: Point?) }

fun readOpt(o: Opt): Int = when (o) {
    is Opt.Some -> {
        val p = o.p
        p?.x ?: -3
    }
}

fun main(): Unit {
    val o1: Outer? = Outer(null)
    val o2: Outer? = Outer(Point(12, 34))
    println("${o1?.inner?.x ?: -1} ${o2?.inner?.x ?: -1}")
    val h = Holder(null, null)
    val tagNull = if (h.tag == null) -9 else 1
    println("${h.inner?.x ?: -2} ${tagNull}")
    val e1 = Opt.Some(null, null)
    val e2 = Opt.Some("ok", Point(55, 0))
    println("${readOpt(e1)} ${readOpt(e2)}")
    val b = Box(Outer(null))
    println("${b.value.inner?.x ?: -4}")
}
"#;
    assert_both_native_streams(
        source,
        b"-1 12
-2 -9
-3 55
-4
",
        b"",
    );
}

/// SPEC-1226：内建 `toString()` 的安全调用（`Int?`/`Long?`/`Boolean?`/`Char?`/`Float?`/`Double?`/`String?`
/// 及不可空 `Int`/`String` 接收者、Elvis 回退与 `x?.toLong()?.toString()` 链式调用）。
#[test]
fn safe_builtin_to_string_calls_run_on_both_entries() {
    let source = r#"
fun intText(x: Int?): String? = x?.toString()
fun longText(x: Long?): String? = x?.toString()
fun boolText(x: Boolean?): String? = x?.toString()
fun charText(x: Char?): String? = x?.toString()
fun floatText(x: Float?): String? = x?.toString()
fun doubleText(x: Double?): String? = x?.toString()
fun strText(x: String?): String? = x?.toString()
fun nonNullIntText(x: Int): String? = x?.toString()
fun nonNullStrText(x: String): String? = x?.toString()
fun chainText(x: Int?): String? = x?.toLong()?.toString()

fun main(): Unit {
    val i1 = intText(42)
    val i2 = intText(null)
    println(i1 ?: "null")
    println(i2 ?: "null")
    val l1 = longText(99L)
    val l2 = longText(null)
    println(l1 ?: "null")
    println(l2 ?: "null")
    val b1 = boolText(true)
    val b2 = boolText(null)
    println(b1 ?: "null")
    println(b2 ?: "null")
    val c1 = charText('Z')
    val c2 = charText(null)
    println(c1 ?: "null")
    println(c2 ?: "null")
    val f1 = floatText(1.5f)
    val f2 = floatText(null)
    println(f1 ?: "null")
    println(f2 ?: "null")
    val d1 = doubleText(2.25)
    val d2 = doubleText(null)
    println(d1 ?: "null")
    println(d2 ?: "null")
    val s: String? = "hi"
    val s1 = strText(s)
    val s2 = strText(null)
    println(s1 ?: "null")
    println(s2 ?: "null")
    if (s != null) { println(s) }
    val ni = nonNullIntText(7)
    val ns = nonNullStrText("ok")
    println(ni ?: "null")
    println(ns ?: "null")
    val ch1 = chainText(12)
    val ch2 = chainText(null)
    println(ch1 ?: "null")
    println(ch2 ?: "null")
}
"#;
    assert_both_native_streams(
        source,
        b"42\nnull\n99\nnull\ntrue\nnull\nZ\nnull\n1.5\nnull\n2.25\nnull\nhi\nnull\nhi\n7\nok\n12\nnull\n",
        b"",
    );
}

/// SPEC-1227：可空安全方法调用的 `present` 实参内含嵌套 `NullBranch`（`b?.n ?: 0` / `b?.get() ?: 0`）
/// 时，若 `present` 执行了外层 MoveOnly 具名绑定 `b` 的最后一次使用析构，空边 `absent` 须补齐对称析构；
/// 若 `b` 在调用后仍被使用，则两条路径均保留 `b`。
#[test]
fn safe_call_nested_null_branch_arguments_drop_symmetrically_in_both_entries() {
    let source = r#"
class C(val n: Int) {
    deinit() { println("drop ${this.n}") }
    fun get(): Int = this.n
    fun add(v: Int): Int = this.n + v
}

fun combineMember(hasA: Boolean, hasB: Boolean): Int {
    val a: C? = if (hasA) C(10) else null
    val b: C? = if (hasB) C(2) else null
    return a?.add(b?.n ?: 0) ?: -1
}

fun combineCall(hasA: Boolean, hasB: Boolean): Int {
    val a: C? = if (hasA) C(20) else null
    val b: C? = if (hasB) C(3) else null
    return a?.add(b?.get() ?: 0) ?: -2
}

fun keepB(hasA: Boolean, hasB: Boolean): Int {
    val a: C? = if (hasA) C(30) else null
    val b: C? = if (hasB) C(4) else null
    val r = a?.add(b?.n ?: 0) ?: 0
    return r + (b?.n ?: 0)
}

fun main(): Unit {
    println("${combineMember(true, true)}")
    println("${combineMember(true, false)}")
    println("${combineMember(false, true)}")
    println("${combineMember(false, false)}")
    println("${combineCall(true, true)}")
    println("${combineCall(false, true)}")
    println("${keepB(true, true)}")
    println("${keepB(false, true)}")
}
"#;
    assert_both_native_streams(
        source,
        b"drop 2\ndrop 10\n12\ndrop 10\n10\ndrop 2\n-1\n-1\ndrop 3\ndrop 20\n23\ndrop 3\n-2\ndrop 4\ndrop 30\n38\ndrop 4\n4\n",
        b"",
    );
}

#[test]
fn safe_builtin_to_string_borrows_field_and_rc_payload_receivers() {
    let source = r#"
class Inner(val s: String?)
class Outer(val inner: Inner)

fun fromField(b: Inner): String? = b.s?.toString()
fun fromRc(r: Rc<Inner>): String? = r.value.s?.toString()

fun main(): Unit {
    val b1 = Inner("hi")
    val b2 = Inner(null)
    println("${fromField(b1) ?: "none"} ${fromField(b2) ?: "none"} ${(b1.s)?.toString() ?: "none"}")
    val r1 = Rc(Inner("rc"))
    val r2 = Rc(Inner(null))
    println("${fromRc(r1) ?: "none"} ${fromRc(r2) ?: "none"}")
    val o = Outer(Inner("ok"))
    println("${o.inner.s?.toString() ?: "none"}")
}
"#;
    assert_both_native_streams(source, b"hi none hi\nrc none\nok\n", b"");
}

/// 可空安全方法调用按值消费具名 MoveOnly 局部（含/不含 deinit()），非空边移入 callee，
/// 空边补齐对称析构；同时验证括号包裹的具名局部与 Value 形参。
#[test]
fn safe_call_moves_named_move_only_argument_symmetrically_in_both_entries() {
    let source = r#"
class Plain(val id: Int)
class Res(val id: Int) {
    deinit() { println("drop:${this.id}") }
}
class BoxObj(val tag: Int) {
    fun takePlain(own p: Plain): Int = this.tag + p.id
    fun takeRes(own r: Res): Int = this.tag + r.id
}

fun callPlain(flag: Boolean): Int {
    val obj: BoxObj? = if (flag) BoxObj(100) else null
    val p = Plain(7)
    return obj?.takePlain(p) ?: -1
}

fun callRes(flag: Boolean): Int {
    val obj: BoxObj? = if (flag) BoxObj(100) else null
    val r = Res(7)
    return obj?.takeRes(r) ?: -1
}

fun callGroupedParam(flag: Boolean, own r: Res): Int {
    val obj: BoxObj? = if (flag) BoxObj(200) else null
    return obj?.takeRes((r)) ?: -2
}

fun main(): Unit {
    println("${callPlain(true)} ${callPlain(false)}")
    println("${callRes(true)} ${callRes(false)}")
    println("${callGroupedParam(true, Res(3))} ${callGroupedParam(false, Res(4))}")
}
"#;
    assert_both_native_streams(
        source,
        b"107 -1\ndrop:7\ndrop:7\n107 -1\ndrop:3\ndrop:4\n203 -2\n",
        b"",
    );
}
