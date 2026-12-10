//! SPEC-0915：`koven.concurrent` 的 `thread`/`Thread<T>`/`join` 前端检查。
//!
//! 只验证 Phase 2–3（`kovenc check`）与构建失败的结构化边界；线程 lowering 属于 ADR-0045 切片 2。
use super::*;

/// 以 JSON 诊断格式检查单文件，返回退出码与全部诊断码。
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

/// Guide 13 的线程表面经 wildcard 或 exact import 都能通过检查；推出的 `T` 交给 `join`。
#[test]
fn imported_thread_surface_checks() {
    for (name, text) in [
        (
            "wildcard",
            r#"import koven.concurrent.*

fun compute(): Int = 40 + 2

fun main(): Unit {
    val worker: Thread<Int> = thread(move { compute() })
    val answer: Int = worker.join()
    println("${answer}")
}
"#,
        ),
        (
            "exact",
            r#"import koven.concurrent.Thread
import koven.concurrent.thread

fun main(): Unit {
    val label = "owned".clone()
    val worker: Thread<String> = thread(move { label.clone() })
    println(worker.join())
}
"#,
        ),
        (
            "implicit-join",
            r#"import koven.concurrent.*

fun main(): Unit {
    val worker = thread(move { 7 })
}
"#,
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(0), "{name}: {codes:?} {errors}");
    }
}

/// 名称只由 import 引入：未 import 时 `thread` 与 `Thread` 都未解析（L0080），不属于内建环境。
#[test]
fn thread_names_require_an_import() {
    let (status, codes, errors) = check_codes(
        "no-import",
        "fun main(): Unit {\n    val worker: Thread<Int> = thread(move { 1 })\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert!(codes.iter().all(|code| code == "L0080"), "{errors}");
    assert_eq!(codes.len(), 2, "{errors}");
}

/// 跨线程 effect 与 Transferable：不可转移的 capture 报 L0139，不可转移的结果报 L0141；
/// `Thread<T>` 本身不可转移，也不可复制。
#[test]
fn thread_rejects_non_transferable_values() {
    for (name, text, code) in [
        (
            "rc-capture",
            "import koven.concurrent.*\nfun main(): Unit {\n    val shared = Rc(1)\n    val worker = thread(move { shared.value })\n}\n",
            "L0139",
        ),
        (
            "rc-result",
            "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { Rc(1) })\n}\n",
            "L0141",
        ),
        (
            "thread-result",
            "import koven.concurrent.*\nfun main(): Unit {\n    val outer = thread(move { thread(move { 1 }) })\n}\n",
            "L0141",
        ),
        (
            "joined-twice",
            "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { 1 })\n    val first = worker.join()\n    val second = worker.join()\n}\n",
            "L0131",
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(1), "{name}: {errors}");
        assert!(
            codes.iter().any(|actual| actual == code),
            "{name}: {errors}"
        );
    }
}

/// effect 绑定实际标准源中的声明：用户自己同签名的 `thread` 不获得跨线程检查。
#[test]
fn user_thread_function_has_no_cross_thread_effect() {
    let (status, codes, errors) = check_codes(
        "user-thread",
        "fun <T> thread(own body: move () -> T): Int = 0\nfun main(): Unit {\n    val shared = Rc(1)\n    val n = thread(move { shared.value })\n}\n",
    );
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// 本切片不降级线程：构建返回结构化失败而不是 panic。
#[test]
fn thread_build_fails_with_a_structured_error() {
    let directory = TestDirectory::create();
    let source = directory.join("worker.ko");
    fs::write(
        &source,
        "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { 1 })\n    val n = worker.join()\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("build"), source.as_os_str()]);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}
