//! SPEC-1373：`owner.field?.clone()` 就地借用可空 `String` 字段。
use super::assert_both_native_entries;

/// 只复制存在的载荷；字段借用在汇合后归还，所有者恰好析构一次且之后仍可读取。
#[test]
fn nullable_string_fields_clone_without_moving_the_owner() {
    assert_both_native_entries(
        r#"class K(val s: String?) { deinit() { println("drop") } }
class W(val k: K)
fun text(k: K): String = k.s?.clone() ?: "none"
fun nested(w: W): String? = w.k.s?.clone()
fun local(present: Boolean): String {
    val k = K(if (present) "yes" else null)
    val copy = k.s?.clone()
    val again = k.s?.clone() ?: "again"
    println(again)
    return copy ?: "nil"
}
fun main() {
    println(text(K("a")))
    println(text(K(null)))
    val w = W(K("w"))
    val n = nested(w)
    println(n ?: "nil")
    println(w.k.s?.clone() ?: "nil")
    println(local(true))
    println(local(false))
    println("end")
}
"#,
        b"drop\na\ndrop\nnone\nw\nw\nyes\ndrop\nyes\nagain\ndrop\nnil\nend\ndrop\n",
    );
}
