//! SPEC-0917：`koven.concurrent` 的 `channel`/`Channel`/`Sender`/`Receiver` 前端检查。
//!
//! 只验证 Phase 2–3（`kovenc check`）与构建失败的结构化边界；channel lowering 属于 ADR-0045 切片 3 后端。
use super::*;

/// 以 JSON 诊断格式检查单文件，返回退出码与诊断码。
fn check_codes(name: &str, text: &str) -> (Option<i32>, Vec<String>, String) {
    let directory = TestDirectory::create();
    let source = directory.join(&format!("{name}.ko"));
    fs::write(&source, text).unwrap();
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        source.as_os_str(),
    ]);
    let errors = String::from_utf8(output.stderr).unwrap();
    let codes = errors
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| value["code"].as_str().map(str::to_owned))
        .collect();
    (output.status.code(), codes, errors)
}

/// Guide 13 的 channel 表面：按名解构、显式 clone 形成多生产者、`send` 移入、`receive` 交付 `T?`；
/// `T : Transferable` 时 `Sender<T>` 可被 move 线程捕获。
#[test]
fn imported_channel_surface_checks() {
    for (name, text) in [
        (
            "wildcard",
            r#"import koven.concurrent.*

fun main(): Unit {
    val (sender, receiver) = channel<String>()
    val extra = sender.clone()
    val producer = thread(move { extra.send("hi") })
    val delivered: Boolean = sender.send("direct".clone())
    val text: String? = receiver.receive()
    val sent: Boolean = producer.join()
}
"#,
        ),
        (
            "exact",
            r#"import koven.concurrent.Channel
import koven.concurrent.Receiver
import koven.concurrent.Sender
import koven.concurrent.channel

fun drain(receiver: Receiver<Int>): Int {
    val first = receiver.receive()
    return first ?: 0
}

fun main(): Unit {
    val pair: Channel<Int> = channel<Int>()
    val (sender, receiver) = pair
    val tx: Sender<Int> = sender
    val ok = tx.send(3)
    println("${drain(receiver)}")
}
"#,
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(0), "{name}: {codes:?} {errors}");
    }
}

/// 成员只借用接收者：同一端点可多次 send/receive，借用形参与字段上的端点可调用，具名实参照常映射。
#[test]
fn channel_members_borrow_their_receiver() {
    let (status, codes, errors) = check_codes(
        "borrowing",
        r#"import koven.concurrent.*

class Holder(val tx: Sender<Int>)

fun push(tx: Sender<Int>): Boolean = tx.send(1)

fun main(): Unit {
    val (sender, receiver) = channel<Int>()
    val first = sender.send(1)
    val second = sender.send(value = 2)
    val viaParameter = push(sender)
    val holder = Holder(sender.clone())
    val viaField = holder.tx.send(3)
    val a = receiver.receive()
    val b = receiver.receive()
}
"#,
    );
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// V1 验收程序 `worker_pipeline` 的源码整体通过前端检查（线程体以 `return` 结尾依赖 SPEC-0916）。
#[test]
fn worker_pipeline_program_checks() {
    let program = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/programs/worker_pipeline/main.ko"
    );
    let text = fs::read_to_string(program).unwrap();
    let (status, codes, errors) = check_codes("worker_pipeline", &text);
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// 名称只由 import 引入；端点不可构造。
#[test]
fn channel_names_require_an_import_and_endpoints_are_not_constructible() {
    let (status, codes, errors) = check_codes(
        "no-import",
        "fun main(): Unit {\n    val pair = channel<Int>()\n    val tx: Sender<Int>? = null\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert!(codes.iter().all(|code| code == "L0080"), "{errors}");
    assert_eq!(codes.len(), 2, "{errors}");
    let (status, codes, errors) = check_codes(
        "construct",
        "import koven.concurrent.*\nfun main(): Unit {\n    val tx = Sender(1)\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert!(codes.iter().any(|code| code == "L0143"), "{errors}");
}

/// 成员合同：`send` 实参按 `T` 检查并被移入；端点不可复制；`Sender<Rc<…>>` 不可转移，
/// 被 move 线程捕获报 L0139。
#[test]
fn channel_members_enforce_types_and_ownership() {
    for (name, text, code) in [
        (
            "send-type",
            "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<String>()\n    val ok = sender.send(1)\n}\n",
            "L0084",
        ),
        (
            "send-moves",
            "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<String>()\n    val text = \"x\".clone()\n    val ok = sender.send(text)\n    println(text)\n}\n",
            "L0131",
        ),
        (
            "receiver-move-only",
            "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<Int>()\n    val moved = receiver\n    val value = receiver.receive()\n}\n",
            "L0131",
        ),
        (
            "rc-sender-capture",
            "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<Rc<Int>>()\n    val worker = thread(move { sender.send(Rc(1)) })\n}\n",
            "L0139",
        ),
        (
            "unknown-member",
            "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<Int>()\n    val n = receiver.size()\n}\n",
            // 与 Rc、Thread 等内建类型的未知成员一致。
            "L0165",
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(1), "{name}: {errors}");
        assert!(
            codes.iter().any(|actual| actual == code),
            "{name}: {codes:?} {errors}"
        );
    }
}

/// 本切片不降级 channel：构建返回结构化失败而不是 panic。
#[test]
fn channel_build_fails_with_a_structured_error() {
    let directory = TestDirectory::create();
    let source = directory.join("pipe.ko");
    fs::write(
        &source,
        "import koven.concurrent.*\nfun main(): Unit {\n    val (sender, receiver) = channel<Int>()\n    val ok = sender.send(1)\n    val n = receiver.receive()\n}\n",
    )
    .unwrap();
    let executable = directory.join("pipe");
    let output = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    let errors = String::from_utf8(output.stderr).unwrap();
    // 失败须来自后端边界（而非用法错误或前端诊断），且不 panic。
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(errors.contains("native build failed"), "{errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}
