//! SPEC-0935：MoveOnly enum 的消费式匹配（Guide 10）。owned subject 在 `is` 分支读取
//! MoveOnly payload 即整体消费 subject：取出该 payload，同一 case 的其余 payload 当场 drop。
//! 每个程序在单文件与项目两种入口各跑一次。
use super::assert_both_native_streams;

/// owned 形参的 `when` 分支各自取出 payload；未消费的分支照常释放 subject。
#[test]
fn owned_subject_when_branches_take_payloads_in_both_entries() {
    assert_both_native_streams(
        r#"enum class Msg {
    Text(body: String),
    Quit
}

fun handle(own m: Msg): String =
    when (m) {
        is Msg.Text -> m.body
        is Msg.Quit -> "quit"
    }

fun main(): Unit {
    println(handle(Msg.Text("hi")))
    println(handle(Msg.Quit))
}
"#,
        b"hi\nquit\n",
        b"",
    );
}

/// `when`、局部 `val` 上的 `if (is)`、`!is` 提前返回三种收窄都可取出；Copyable payload
/// 先复制读取不消费 subject。
#[test]
fn narrowed_subjects_take_payloads_in_every_flow_form_in_both_entries() {
    assert_both_native_streams(
        r#"enum class Msg { Text(body: String, n: Int), Pair2(a: String, b: String), Quit }
fun keep(own s: String): String = s + "!"
fun handle(own m: Msg): String = when (m) {
    is Msg.Text -> { val n = m.n; m.body + "/" + "${n}" }
    is Msg.Pair2 -> keep(m.b)
    is Msg.Quit -> "quit"
}
fun local(flag: Boolean): String {
    val m = if (flag) Msg.Pair2("x", "y") else Msg.Quit
    if (m is Msg.Pair2) return m.a
    return "none"
}
fun early(own m: Msg): String {
    if (m !is Msg.Text) return "skip"
    val body = m.body
    return body + body
}
fun main(): Unit {
    println(handle(Msg.Text("hi", 3)))
    println(handle(Msg.Pair2("a", "b")))
    println(handle(Msg.Quit))
    println(local(true))
    println(local(false))
    println(early(Msg.Text("ab", 1)))
    println(early(Msg.Quit))
}
"#,
        b"hi/3\nb!\nquit\nx\nnone\nabab\nskip\n",
        b"",
    );
}

/// 资源 payload：取出 `a` 时同一 case 的 `b` 当场析构（先于后续语句），`a` 随新 owner 析构。
#[test]
fn remaining_resource_payloads_drop_at_the_take_in_both_entries() {
    assert_both_native_streams(
        r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Two(a: R, b: R), Quit }
fun keep(own r: R): Unit { println("keep " + r.n) }
fun take(own m: Msg): Unit {
    if (m !is Msg.Two) return
    val a = m.a
    println("took")
    keep(a)
    println("end")
}
fun main(): Unit { take(Msg.Two(R("a"), R("b"))); println("main") }
"#,
        b"drop b\ntook\nkeep a\ndrop a\nend\nmain\n",
        b"",
    );
}
