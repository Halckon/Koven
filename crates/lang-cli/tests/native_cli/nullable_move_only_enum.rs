//! SPEC-1294：可空 MoveOnly `enum class?` 的局部变量初始化、判空、非空断言与值类字段存储。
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
