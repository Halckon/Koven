//! SPEC-1308：可空 MoveOnly `enum class?` 的局部变量初始化、判空、非空断言与值类字段存储。
use super::assert_both_native_entries;

#[test]
fn nullable_move_only_enum_local_null_check_unwrap_and_field_work() {
    assert_both_native_entries(
        r#"
enum class Msg {
    Text(body: String),
    Empty
}

value class Envelope(val msg: Msg?)

fun main(): Unit {
    val m1: Msg? = Msg.Text("hi")
    val m2: Msg? = Msg.Empty
    val m3: Msg? = null
    println("${m1 != null},${m2 != null},${m3 == null}")

    val t = m1!!
    println("${t is Msg.Text}")

    val e1 = Envelope(Msg.Text("wrap"))
    val e2 = Envelope(null)
    println("env ok")
}
"#,
        b"true,true,true\ntrue\nenv ok\n",
    );
}

#[test]
fn nullable_move_only_enum_two_arm_when_narrows_and_borrows() {
    assert_both_native_entries(
        r#"
enum class Msg {
    Text(s: String),
    Num(n: Int)
}

fun make(flag: Boolean): Msg? {
    if (flag) {
        return Msg.Text("hello")
    }
    return null
}

fun tagOf(borrow m: Msg): Int {
    return when (m) {
        is Msg.Text -> 10
        is Msg.Num -> 20
    }
}

fun classifyOwn(own m: Msg?): Int {
    return when (m) {
        null -> 0
        else -> tagOf(m)
    }
}

fun classifyTemp(flag: Boolean): Int {
    return when (make(flag)) {
        null -> 0
        else -> 1
    }
}

fun main(): Unit {
    val a: Msg? = null
    val b: Msg? = Msg.Text("hi")
    val c: Msg? = Msg.Num(7)
    val r1 = when (a) {
        null -> 0
        else -> tagOf(a)
    }
    val r2 = when (b) {
        null -> 0
        else -> tagOf(b)
    }
    val r3 = when (c) {
        null -> 0
        else -> tagOf(c)
    }
    println("${r1} ${r2} ${r3}")
    println("${classifyOwn(null)} ${classifyOwn(Msg.Text("x"))} ${classifyOwn(Msg.Num(9))}")
    println("${classifyTemp(false)} ${classifyTemp(true)}")
}
"#,
        b"0 10 20\n0 10 20\n0 1\n",
    );
}

#[test]
fn nullable_move_only_enum_boxed_payload_and_early_return() {
    assert_both_native_entries(
        r#"
class Boxed(val id: Int)

enum class Msg {
    Text(s: String),
    Wrapped(b: Boxed)
}

fun tagOf(borrow m: Msg): Int {
    return when (m) {
        is Msg.Text -> 10
        is Msg.Wrapped -> 20
    }
}

fun earlyReturnStmt(own m: Msg?): Int {
    when (m) {
        null -> return -1
        else -> return tagOf(m)
    }
}

fun main(): Unit {
    val a: Msg? = null
    val b: Msg? = Msg.Text("hi")
    val c: Msg? = Msg.Wrapped(Boxed(42))
    val r1 = when (a) {
        null -> 0
        else -> tagOf(a)
    }
    val r2 = when (b) {
        null -> 0
        else -> tagOf(b)
    }
    val r3 = when (c) {
        null -> 0
        else -> tagOf(c)
    }
    println("${r1} ${r2} ${r3}")
    println("${earlyReturnStmt(null)} ${earlyReturnStmt(Msg.Text("ok"))} ${earlyReturnStmt(Msg.Wrapped(Boxed(7)))}")
}
"#,
        b"0 10 20\n-1 10 20\n",
    );
}
