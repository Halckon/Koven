//! SPEC-0969：`koven.system.exitProcess` 立即结束整个进程（Guide 13 进程退出）。
//!
//! 进程退出只能在子进程里观察，这里全部经 `kovenc run` 的单文件与项目入口运行。
use super::*;

/// 以 `exitProcess` 结束时 stdout 只含调用前已写出的字节，局部的 `deinit` 不运行，
/// 父进程观察到 status 的低 8 位；`Nothing` 结果可用作 `if` 分支。
fn assert_exit(source_text: &str, code: i32, stdout: &[u8]) {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(&source, source_text).expect("exit source");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"exit-process\"\nsource-roots = [\"src\"]\n",
    )
    .expect("exit manifest");
    let single = run([OsStr::new("run"), source.as_os_str()]);
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ]);
    for (mode, result) in [("single", single), ("project", project)] {
        assert_eq!(result.status.code(), Some(code), "{mode}: {result:?}");
        assert_eq!(result.stdout, stdout, "{mode}: {result:?}");
        assert!(result.stderr.is_empty(), "{mode}: {result:?}");
    }
}

#[test]
fn exit_process_skips_destructors_and_reports_the_low_eight_bits() {
    assert_exit(
        r#"import koven.system.exitProcess

class Noisy(val name: String) {
    deinit() { println("drop " + this.name) }
}

fun pick(flag: Boolean): Int = if (flag) 1 else exitProcess(263)

fun main(): Unit {
    val noisy = Noisy("local")
    println("before ${noisy.name}")
    val value = pick(false)
    println("unreachable ${value}")
}
"#,
        7,
        b"before local\n",
    );
}

#[test]
fn exit_process_status_zero_and_plain_codes_pass_through_run() {
    assert_exit(
        "import koven.system.exitProcess\nfun main(): Unit {\n    println(\"bye\")\n    exitProcess(0)\n}\n",
        0,
        b"bye\n",
    );
    assert_exit(
        "import koven.system.exitProcess\nfun main(): Result<Unit, String> {\n    exitProcess(3)\n}\n",
        3,
        b"",
    );
}

/// 子线程调用结束整个进程：主线程不再输出，另一个阻塞在 receive 上的线程不被 join。
#[test]
fn exit_process_from_a_worker_ends_the_whole_process_without_joining() {
    assert_exit(
        r#"import koven.concurrent.*
import koven.system.exitProcess

fun main(): Unit {
    val (sender, receiver) = channel<Int>()
    val blocked = thread(move {
        val got = receiver.receive()
        println("blocked woke")
    })
    // 只返回 Nothing 的 lambda 不提供推导依据（Guide 07），因此显式写出结果类型。
    val worker = thread<Int>(move { exitProcess(5) })
    worker.join()
    println("main continued")
    sender.send(1)
}
"#,
        5,
        b"",
    );
}

#[test]
fn exit_process_requires_an_import_and_the_primitive_stays_private() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for (text, code) in [
        ("fun main(): Unit { exitProcess(1) }\n", "L0080"),
        ("fun main(): Unit { processExit(1) }\n", "L0164"),
    ] {
        fs::write(&source, text).expect("negative source");
        let result = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(result.status.code(), Some(1), "{text}: {result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(code),
            "{text}: {result:?}"
        );
    }
}
