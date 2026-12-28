//! SPEC-1360：同步回调内再写一个同步回调，内层可借用外层的参数、局部值与外层已有的共享捕获。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// 内层只借用外层已捕获的值，或完全不捕获。
#[test]
fn child_callback_reborrows_the_parent_capture() {
    assert_both_native_entries(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() {
    val offset = 10
    val label = "sum"
    println("${apply { x -> apply { y -> y + offset } }}")
    println("${apply { x -> apply { y -> y + 1 } + x }}")
    println("${apply { x -> apply { y -> x + y + offset } }}")
    println("${label} ${offset}")
}
"#,
        b"11\n3\n12\nsum 10\n",
    );
}

/// 内层同时借用外层参数、外层局部与两层之外的列表；列表在全部回调结束后仍可读。
#[test]
fn child_callback_borrows_parameters_locals_and_outer_containers() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val rows = listOf(1, 2, 3)
    val names = listOf("a", "b")
    val scale = 10
    val sums = rows.map { row ->
        val base = row * scale
        rows.fold(0) { acc, cell -> acc + base + cell }
    }
    println("${sums[0]} ${sums[1]} ${sums[2]}")
    names.forEach { left ->
        names.forEach { right -> println("${left}${right}${scale}") }
    }
    println("${rows.size} ${names.size}")
}
"#,
        b"36 66 96\naa10\nab10\nba10\nbb10\n3 2\n",
    );
}

/// 外层回调自己的 MoveOnly 局部只借给内层：每轮外层调用结束时恰好析构一次，
/// 被两层借用的外部 owner 在最后一次使用后析构一次。
#[test]
fn child_callback_does_not_take_over_owner_cleanup() {
    assert_both_native_entries(
        r#"class Token(val id: Int) { deinit() { println("drop ${id}") } }
fun twice(f: (Int) -> Int): Int = f(1) + f(2)
fun main() {
    val shared = Token(100)
    val total = twice { x ->
        val local = Token(x)
        val inner = twice { y -> y + local.id + shared.id }
        println("inner ${inner}")
        inner
    }
    println("total ${total}")
    println("after ${shared.id}")
}
"#,
        b"inner 205\ndrop 1\ninner 207\ndrop 2\ntotal 412\nafter 100\ndrop 100\n",
    );
}

fn assert_build_unsupported(source_text: &str) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, source_text).expect("source write");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!output.exists(), "{built:?}");
}

/// Narrow direct three-layer Borrow extension: each nested invocation lends
/// the actual outer formal through its immediate parent's shared environment.
#[test]
fn third_direct_callback_reborrows_the_immediate_parent_capture() {
    assert_both_native_entries(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { x -> apply { y -> apply { z -> x + z } + y } }}") }
"#,
        b"3\n",
    );
}

/// 拒绝对照：四层回调、不同捕获身份、内层借用外层的函数值形参、内层借用已收窄的可空值。
#[test]
fn deeper_nesting_and_proof_carrying_captures_stay_rejected() {
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun shift(n: Int?): Int {
    if (n != null) { return apply { x -> apply { y -> y + n + x } } }
    return 0
}
fun main() { println("${shift(3)}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { w -> apply { x -> apply { y -> apply { z -> w + z } + y } + x } }}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { x -> apply { y -> apply { z -> y + z } + x } }}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun other(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { x -> apply { y -> other { z -> x + z } + y } }}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { x -> apply { y -> apply(f = { z -> x + z }) + y } }}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun main() { println("${apply { x -> apply { y -> val f: (Int) -> Int = { z -> x + z }; apply(f) + y } }}") }
"#,
    );
    assert_build_unsupported(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
fun outer(g: (Int) -> Int): Int = apply { x -> apply { y -> g(y) } }
fun main() { println("${outer { n -> n + 1 }}") }
"#,
    );
}
