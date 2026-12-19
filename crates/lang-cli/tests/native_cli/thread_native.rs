//! SPEC-0918：受限线程的 lowering 与运行（ADR-0045 切片 2，POSIX 策略）。
//!
//! 每个用例的输出都与调度无关：worker 的输出只出现在 main 等待它（显式或隐式 join）之前，
//! 隐式 join 的用例里 main 在 spawn 后不再输出，因此只有真的在作用域末尾 join 才能稳定看到 worker 的输出。
use super::*;

/// join 交付 Copyable、MoveOnly（String、class）与 Unit 结果；move 闭包捕获 MoveOnly 值与容器；
/// 多个线程并存；作用域末尾隐式 join。单文件与项目入口一致。
#[test]
fn threads_join_results_and_join_implicitly_at_scope_end() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

class Counter(val value: Int)

fun main(): Unit {
    val label = "worker"
    val greeting = thread(move { "hello from " + label })
    val first = thread(move { 1 + 2 })
    val second = thread(move { 10 * 4 })
    val total = first.join() + second.join()
    println(greeting.join())
    println("total ${total}")
    val counter = thread(move { Counter(7) }).join()
    println("counter ${counter.value}")
    val names = listOf("a", "b")
    println("size ${thread(move { names.size }).join()}")
    val unit = thread(move { println("unit result") })
    unit.join()
    val implicit = thread(move { println("implicit join") })
}
"#,
        b"hello from worker\ntotal 43\ncounter 7\nsize 2\nunit result\nimplicit join\n",
    );
}

/// 同一个函数中，只有实际派发给线程的闭包能据此进入资源析构规划。
#[test]
fn thread_spawn_selects_only_its_own_resource_lambda() {
    let program = r#"import koven.concurrent.*

class Payload { deinit() { println("drop") } }

fun main(): Unit {
    val worker = thread(move { Payload() })
}
"#;
    assert_both_native_entries(program, b"drop\n");

    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let executable = directory.join("out");
    let uncalled = program.replace(
        "    val worker",
        "    val unused = move { Payload() }\n    val worker",
    );
    fs::write(&source, uncalled).unwrap();
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    let built = build(source.as_os_str(), "main", executable.as_os_str());
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    assert!(
        String::from_utf8_lossy(&built.stderr).contains("UnsupportedNode"),
        "{built:?}"
    );
    assert!(!executable.exists());
}

/// 提前 return 也在离开作用域前 join：worker 的输出必然先于调用方打印的结果。
#[test]
fn early_return_joins_live_threads_before_leaving() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

fun spawnThenReturn(flag: Boolean): Int {
    val worker = thread(move { println("joined before return") })
    if (flag) {
        return 1
    }
    return 2
}

fun main(): Unit {
    val result = spawnThenReturn(true)
    println("result ${result}")
}
"#,
        b"joined before return\nresult 1\n",
    );
}

/// `Thread<T>` 是普通的 owned 值：可作为返回值与 owned 形参跨函数传递，返回后由调用方 join 或隐式 join。
#[test]
fn thread_handles_cross_function_boundaries() {
    assert_both_native_entries(
        r#"import koven.concurrent.*

fun make(): Thread<Int> = thread(move { 40 })

fun take(own t: Thread<Int>): Int = t.join() + 2

fun idle(): Thread<Unit> {
    val t = thread(move { println("idle worker") })
    return t
}

fun main(): Unit {
    println("${take(make())}")
    val i = idle()
}
"#,
        b"42\nidle worker\n",
    );
}

/// worker abort 即进程 abort（Guide 13），报告来自 worker 内的源码位置。
#[test]
fn worker_abort_aborts_the_process() {
    let directory = TestDirectory::create();
    let source = directory.join("abort.ko");
    let text = "import koven.concurrent.*\n\nfun fail(code: Int): Int {\n    if (code > 0) {\n        error(\"worker failed\")\n    }\n    return code\n}\n\nfun main(): Unit {\n    val code = 3\n    val worker = thread(move { fail(code) })\n    val n = worker.join()\n    println(\"unreachable ${n}\")\n}\n";
    fs::write(&source, text).unwrap();
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(134), "{executed:?}");
    assert!(executed.stdout.is_empty(), "{executed:?}");
    assert_eq!(
        String::from_utf8_lossy(&executed.stderr),
        format!(
            "abort: worker failed\n  at {}:5:9\n",
            source.to_str().unwrap()
        )
    );
}

/// 循环中的 spawn 复用入口块的句柄槽：在 256 KiB 主线程栈下 spawn 并 join 两万次，若每次迭代都在
/// 栈上新增一个槽（约 16 字节）就会溢出崩溃。
#[cfg(unix)]
#[test]
fn spawning_in_a_loop_does_not_grow_the_stack() {
    let directory = TestDirectory::create();
    let source = directory.join("loop.ko");
    fs::write(
        &source,
        "import koven.concurrent.*\n\nfun main(): Unit {\n    var sum = 0\n    var i = 0\n    while (i < 20000) {\n        val worker = thread(move { 1 })\n        sum = sum + worker.join()\n        i = i + 1\n    }\n    println(\"sum ${sum}\")\n}\n",
    )
    .unwrap();
    let executable = directory.join("loop");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let executed = Command::new("/bin/sh")
        .args(["-c", "ulimit -s 256 && exec \"$0\""])
        .arg(&executable)
        .output()
        .unwrap();
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"sum 20000\n");
}
