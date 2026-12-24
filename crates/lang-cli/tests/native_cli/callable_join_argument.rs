//! SPEC-1363：运行时选出的函数引用直接（或经局部名字）作为同步回调实参。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// `if` 与 `when` 就地选择函数引用；也可先绑定再多次转借，包括标准算法。
#[test]
fn selected_function_reference_is_lent_to_a_callback_parameter() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun add(a: Int, b: Int): Int = a + b
fun sub(a: Int, b: Int): Int = a - b
fun up(a: Int): Int = a + 1
fun down(a: Int): Int = a - 1
fun apply(f: (Int, Int) -> Int): Int = f(9, 4)
fun choose(op: Char): Int = apply(when (op) {
    '+' -> ::add
    else -> ::sub
})
fun main() {
    val plus = true
    println("${apply(if (plus) ::add else ::sub)} ${apply(if (!plus) ::add else ::sub)}")
    println("${choose('+')} ${choose('-')}")
    val step = when (plus) {
        true -> ::up
        false -> ::down
    }
    val xs = listOf(1, 2)
    val first = xs.map(step)
    val second = first.map(step)
    println("${first[0]} ${first[1]} ${second[0]} ${second[1]}")
}
"#,
        b"13 5\n13 5\n2 3 3 4\n",
    );
}

/// 选择条件在前一个实参之后、后一个实参之前求值，且只求值一次。
#[test]
fn selection_runs_in_argument_order() {
    assert_both_native_entries(
        r#"fun up(a: Int): Int = a + 1
fun down(a: Int): Int = a - 1
fun trace(x: Int): Int { println("eval ${x}"); return x }
fun apply(a: Int, f: (Int) -> Int, b: Int): Int { println("call"); return f(a) + b }
fun main() {
    println("${apply(trace(10), if (trace(2) > 1) ::up else ::down, trace(3))}")
}
"#,
        b"eval 10\neval 2\neval 3\ncall\n14\n",
    );
}

/// 局部名字持有工厂汇合出的 `move` 闭包时只借出：两次借出之间环境不得析构，
/// 其 MoveOnly 捕获在函数返回前恰好析构一次。
#[test]
fn lending_a_joined_closure_keeps_its_single_cleanup() {
    assert_both_native_entries(
        r#"class Token(val id: Int) { deinit() { println("drop ${id}") } }
fun make(own token: Token): (Int) -> Int = move { x -> println("use ${token.id}"); x + token.id }
fun apply(f: (Int) -> Int): Int = f(9)
fun run(code: Int): Int {
    val f = when (code) {
        1 -> make(Token(1))
        else -> make(Token(2))
    }
    println("first ${apply(f)}")
    return apply(f)
}
fun main() {
    println("${run(1)}")
    println("${run(5)}")
}
"#,
        b"use 1\nfirst 10\nuse 1\ndrop 1\n10\nuse 2\nfirst 11\nuse 2\ndrop 2\n11\n",
    );
}

/// 拒绝对照：各臂具体布局不同时不擦除、不合并，就地或经局部名字都仍拒绝。
#[test]
fn arms_with_different_layouts_are_not_lent() {
    for source_text in [
        r#"fun add(a: Int): Int = a + 1
fun make(k: Int): (Int) -> Int = move { x -> x + k }
fun apply(f: (Int) -> Int): Int = f(9)
fun main() { val p = true; println("${apply(if (p) ::add else make(3))}") }
"#,
        r#"fun apply(f: (Int) -> Int): Int = f(9)
fun main() {
    val p = true
    val a = 1
    val b = 2
    val f: (Int) -> Int = if (p) ({ x -> x + a }) else ({ x -> x + b })
    println("${apply(f)}")
}
"#,
    ] {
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
}
