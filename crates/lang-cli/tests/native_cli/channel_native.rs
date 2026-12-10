//! SPEC-0919：受限 channel 的 lowering 与运行（ADR-0045 切片 3，POSIX 策略）。
//!
//! 输出与调度无关：worker 只在 main 等待它（join 或阻塞的 receive）之前输出，main 只按收到的值计数。
use super::*;

/// 单线程下的 Guide 13 语义：FIFO 交付；`clone` 形成多发送端；全部发送端析构且队列为空时
/// `receive` 返回 null（先交付剩余值）；接收端析构后 `send` 返回 false 并析构值。
#[test]
fn channel_delivers_in_order_and_reports_closed_endpoints() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

fun releaseSender(own sender: Sender<String>): Unit {
}

fun releaseReceiver(own receiver: Receiver<Int>): Unit {
}

// 可空 String 的 elvis 尚未接通，用 if 取值。
fun text(own value: String?): String {
    if (value != null) {
        return value
    }
    return "none"
}

fun show(flag: Boolean): String {
    if (flag) {
        return "true"
    }
    return "false"
}

fun closedReceiver(): Boolean {
    val (sender, receiver) = channel<Int>()
    releaseReceiver(receiver)
    return sender.send(7)
}

fun main(): Unit {
    val (sender, receiver) = channel<String>()
    val copy = sender.clone()
    println(show(sender.send("one")))
    println(show(copy.send("two")))
    println(text(receiver.receive()))
    releaseSender(sender)
    releaseSender(copy)
    println(text(receiver.receive()))
    println(text(receiver.receive()))

    println(show(closedReceiver()))
}
"#,
        b"true\ntrue\none\ntwo\nnone\nfalse\n",
    );
}

/// V1 验收程序 `worker_pipeline` 的等价改写：多生产者、String 跨线程移交、阻塞 receive、join 与隐式
/// join。原程序中 `result ?: "missing"`（可空 String 的 elvis）尚未接通，这里改写为等价的 if；
/// 其余源码与期望输出均取自 `conformance/programs/worker_pipeline`。
#[test]
fn worker_pipeline_program_runs_with_if_instead_of_elvis() {
    let program = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/programs/worker_pipeline/main.ko"
    );
    let expected = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/programs/worker_pipeline/expected.txt"
    );
    let text = fs::read_to_string(program).unwrap();
    let elvis = "    return result ?: \"missing\"\n";
    assert_eq!(text.matches(elvis).count(), 1, "worker_pipeline 源码已变化");
    let text = text.replace(
        elvis,
        "    if (result != null) {\n        return result\n    }\n    return \"missing\"\n",
    );
    let stdout = fs::read(expected).unwrap();
    assert_both_native_entries(&text, &stdout);
}

/// 接收端阻塞等待：worker 在 main 开始 receive 之后才发送，且只有 worker 析构发送端后才返回 null。
#[test]
fn receive_blocks_until_a_value_or_all_senders_are_gone() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

fun main(): Unit {
    val (sender, receiver) = channel<Int>()
    val worker = thread(move {
        var i = 0
        while (i < 1000) {
            sender.send(i)
            i = i + 1
        }
    })
    var sum = 0
    var done = false
    while (!done) {
        val item = receiver.receive()
        if (item == null) {
            done = true
        } else {
            sum = sum + item
        }
    }
    worker.join()
    println("sum ${sum}")
}
"#,
        b"sum 499500\n",
    );
}

/// 接收端析构时按入队顺序排空并析构剩余的 MoveOnly 元素；此后 send 返回 false 并析构被拒绝的值。
/// 每次析构都由 deinit 输出，漏析构或重复析构都会改变输出。
#[test]
fn dropping_the_receiver_drains_queued_values_and_rejects_later_sends() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

class Token(val label: String) {
    deinit() { println(this.label) }
}

fun release(own receiver: Receiver<Token>): Unit {
    println("closing")
}

fun main(): Unit {
    val (sender, receiver) = channel<Token>()
    sender.send(Token("queued one"))
    sender.send(Token("queued two"))
    release(receiver)
    val late = sender.send(Token("late"))
    if (!late) {
        println("rejected")
    }
}
"#,
        b"closing\nqueued one\nqueued two\nlate\nrejected\n",
    );
}

/// 默认（借用）模式的端点形参可以 send、clone 与 receive；clone 出的发送端交出后析构，
/// 全部发送端析构后 receive 返回 null。
#[test]
fn borrowed_endpoint_parameters_send_clone_and_receive() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

fun fork(s: Sender<Int>): Sender<Int> {
    return s.clone()
}

fun drain(r: Receiver<Int>): Int {
    var total = 0
    var done = false
    while (!done) {
        val got = r.receive()
        if (got == null) {
            done = true
        } else {
            total = total + got
        }
    }
    return total
}

fun produce(s: Sender<Int>, value: Int): Unit {
    s.send(value)
}

fun release(own s: Sender<Int>): Unit {
}

fun main(): Unit {
    val (sender, receiver) = channel<Int>()
    val other = fork(sender)
    produce(other, 3)
    produce(sender, 4)
    release(other)
    release(sender)
    println("${drain(receiver)}")
}
"#,
        b"7\n",
    );
}
