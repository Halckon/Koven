use super::assert_both_native_entries;

#[test]
fn nullable_int_channel_distinguishes_sent_null_from_eof_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.concurrent.*

fun show(value: Int?): Unit {
    if (value == null) {
        println("null")
    } else {
        println("${value}")
    }
}

fun main(): Unit {
    val (sender, receiver) = channel<Int?>()
    val a = sender.send(10)
    val b = sender.send(null)
    val c = sender.send(20)
    if (!a || !b || !c) { error("send failed") }
    show(receiver.receive())
    show(receiver.receive())
    show(receiver.receive())
    show(receiver.receive())
}
"#,
        b"10\nnull\n20\nnull\n",
    );
}

#[test]
fn nullable_string_channel_distinguishes_sent_null_from_eof_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.concurrent.*

fun show(own value: String?): Unit {
    val text = value ?: "null"
    println(text)
}

fun main(): Unit {
    val (sender, receiver) = channel<String?>()
    val a = sender.send("first".clone())
    val b = sender.send(null)
    val c = sender.send("second".clone())
    if (!a || !b || !c) { error("send failed") }
    show(receiver.receive())
    show(receiver.receive())
    show(receiver.receive())
    show(receiver.receive())
}
"#,
        b"first\nnull\nsecond\nnull\n",
    );
}

#[test]
fn closing_nullable_resource_channel_drops_unread_payloads_once_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.concurrent.*

class Token(val label: String) {
    deinit() {
        println("drop:" + this.label)
    }
}

fun dropReceiver(own rx: Receiver<Token?>): Unit {
    println("closing")
}

fun main(): Unit {
    val (sender, receiver) = channel<Token?>()
    val a = sender.send(Token("first"))
    val b = sender.send(null)
    val c = sender.send(Token("second"))
    if (!a || !b || !c) { error("send failed") }
    dropReceiver(receiver)
    val late = sender.send(Token("late"))
    if (late) { error("late send should fail") }
    println("done")
}
"#,
        b"drop:first\ndrop:second\nclosing\ndrop:late\ndone\n",
    );
}
