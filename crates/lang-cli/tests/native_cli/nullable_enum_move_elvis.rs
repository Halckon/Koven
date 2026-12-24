//! SPEC-1401：MoveOnly `enum class` 的 owned Elvis 汇合（形参、局部与发散调用临时值）。
use super::assert_both_native_entries;

#[test]
fn nullable_move_only_enum_owned_elvis() {
    assert_both_native_entries(
        r#"
enum class Msg {
    Code(n: Int),
    Text(s: String)
}

fun describe(own m: Msg): String = when (m) {
    is Msg.Code -> { val n = m.n; "code:${n}" }
    is Msg.Text -> "text:" + m.s
}

fun pickExpr(own e: Msg?): Msg = e ?: Msg.Text("fallback")

fun pickBlock(own e: Msg?): Msg {
    val result = e ?: Msg.Code(7)
    return result
}

fun pickLocal(flag: Boolean): Msg {
    val m: Msg? = if (flag) Msg.Text("ok") else null
    return m ?: Msg.Code(9)
}

fun maybeMsg(flag: Boolean): Msg? = if (flag) Msg.Text("hit") else null

fun pickDiverge(flag: Boolean): String {
    val m = maybeMsg(flag) ?: return "miss"
    return describe(m)
}

fun main(): Unit {
    val a = pickExpr(null)
    val b = pickExpr(Msg.Code(42))
    val c = pickBlock(null)
    val d = pickBlock(Msg.Text("hi"))
    val e = pickLocal(false)
    val f = pickLocal(true)
    println("${describe(a)}|${describe(b)}|${describe(c)}|${describe(d)}")
    println("${describe(e)}|${describe(f)}|${pickDiverge(false)}|${pickDiverge(true)}")
}
"#,
        b"text:fallback|code:42|code:7|text:hi\ncode:9|text:ok|miss|text:hit\n",
    );
}
