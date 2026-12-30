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

/// V1 验收程序 `worker_pipeline` 原样运行：多生产者、String 跨线程移交、阻塞 receive、join、隐式
/// join 与可空 String 的 Elvis（SPEC-0920）；源码与期望输出取自 `conformance/programs/worker_pipeline`。
#[test]
fn worker_pipeline_program_runs_unchanged() {
    let program = include_str!("../../../../conformance/programs/worker_pipeline/main.ko");
    let stdout = include_bytes!("../../../../conformance/programs/worker_pipeline/expected.txt");
    assert_both_native_entries(program, stdout);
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
/// `Receiver<Token>` 是非资源 MoveOnly，`release` 中未使用的 `own receiver` 在函数入口 ASAP 析构，
/// 因此排空发生在 `println("closing")` 之前。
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
        b"queued one\nqueued two\nclosing\nlate\nrejected\n",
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

/// 承载带 `deinit` 载荷的 `Sender<Token>` 仍按非资源 MoveOnly 在最后一次 `send` 后自动关闭，
/// 接收端无需手动释放发送端即可读完队列并收到 `null`，同时收到的 `Token?` 仍按词法作用域析构。
#[test]
fn sender_with_deinit_payload_closes_automatically_after_last_send() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

class Token(val label: String) {
    deinit() { println(this.label) }
}

fun main(): Unit {
    val (sender, receiver) = channel<Token>()
    sender.send(Token("one"))
    sender.send(Token("two"))
    var done = false
    while (!done) {
        val item = receiver.receive()
        if (item == null) {
            println("eof")
            done = true
        } else {
            println("got")
        }
    }
    println("after")
}
"#,
        b"got\none\ngot\ntwo\neof\nafter\n",
    );
}

/// The original Book replay and its existing helper control run in both
/// historical layouts. Bound native execution so a dropped send cannot hang CI.
#[test]
fn indexed_sender_original_and_helper_in_historical_entries() {
    use std::{process::Stdio, time::Duration};
    let sources = [
        include_str!(
            "../../../lang-codegen/src/ssa/refine_tests/control_flow_tests/indexed_sender_direct.ko.in"
        ),
        include_str!(
            "../../../lang-codegen/src/ssa/refine_tests/control_flow_tests/indexed_sender_alternative.ko.in"
        ),
    ];
    assert_eq!(sources.map(str::len), [247, 304]);
    for source in sources {
        let directory = TestDirectory::create();
        let single = directory.join("single.ko");
        fs::write(&single, source).unwrap();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{source}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"indexed-sender\"\nsource-roots = [\"src\"]\n").unwrap();
        for checked in [
            run([OsStr::new("check"), single.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(checked.status.code(), Some(0), "{checked:?}");
            assert!(
                checked.stdout.is_empty() && checked.stderr.is_empty(),
                "{checked:?}"
            );
        }
        let single_exe = directory.join("single-out");
        let project_exe = directory.join("project-out");
        for (built, executable) in [
            (
                run([
                    OsStr::new("build"),
                    single.as_os_str(),
                    OsStr::new("-o"),
                    single_exe.as_os_str(),
                ]),
                single_exe.clone(),
            ),
            (
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    project_exe.as_os_str(),
                ]),
                project_exe.clone(),
            ),
        ] {
            assert_eq!(built.status.code(), Some(0), "{built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{built:?}"
            );
            let ran = bounded_iteration_run::run_with_streams_and_timeout(
                &executable,
                Stdio::piped(),
                Stdio::piped(),
                Duration::from_secs(15),
            );
            assert_eq!(ran.status.code(), Some(0), "{ran:?}");
            assert_eq!(ran.stdout, b"ok\n42\n");
            assert!(ran.stderr.is_empty(), "{ran:?}");
        }
    }
}
