//! `inout` MoveOnly `enum class` 形参与 `inout fun` 接收者的 `when` / `is` 匹配与重赋值（SPEC-1335 G5）。
use super::assert_both_native_entries;

#[test]
fn inout_move_only_enum_when_and_is_read_reassign_and_forward() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) {
    deinit() { println("drop:" + this.id.toString()) }
}

enum class Ev {
    Own(r: Res),
    Text(msg: String),
    Empty;

    inout fun read_id(): Int = when (this) {
        is Ev.Own -> this.r.id
        is Ev.Text -> 100
        is Ev.Empty -> 0
    }
}

fun peek(inout ev: Ev): Int = when (ev) {
    is Ev.Own -> ev.r.id
    is Ev.Text -> 100
    is Ev.Empty -> 0
}

fun take_id_and_clear(inout ev: Ev): Int = when (ev) {
    is Ev.Own -> {
        val id = ev.r.id
        ev = Ev.Empty
        id
    }
    is Ev.Text -> {
        println("text:" + ev.msg)
        ev = Ev.Empty
        100
    }
    is Ev.Empty -> -1
}

fun clear(inout ev: Ev): Unit {
    ev = Ev.Empty
}

fun call_clear(inout ev: Ev): Int = when (ev) {
    is Ev.Own -> {
        val id = ev.r.id
        clear(&ev)
        id
    }
    is Ev.Text -> 100
    is Ev.Empty -> -1
}

fun check_is(inout ev: Ev): Int {
    if (ev is Ev.Own) {
        val id = ev.r.id
        ev = Ev.Empty
        return id
    }
    return 0
}

fun main(): Unit {
    var e1 = Ev.Own(Res(9))
    println("peek:" + peek(&e1).toString())
    println("clear:" + take_id_and_clear(&e1).toString())
    println("after:" + peek(&e1).toString())

    var e2 = Ev.Own(Res(7))
    println("is:" + check_is(&e2).toString())
    println("is2:" + check_is(&e2).toString())

    var e3 = Ev.Own(Res(11))
    println("fwd:" + call_clear(&e3).toString())

    var e4 = Ev.Text("hi")
    println("txt:" + take_id_and_clear(&e4).toString())

    var e5 = Ev.Own(Res(22))
    println("method:" + e5.read_id().toString())
}
"#,
        b"peek:9\ndrop:9\nclear:9\nafter:0\ndrop:7\nis:7\nis2:0\ndrop:11\nfwd:11\ntext:hi\ntxt:100\nmethod:22\ndrop:22\n",
    );
}
