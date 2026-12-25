//! SPEC-1362：带主体的 `when` 在各臂之间选择函数引用或无捕获 lambda。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

const OPERATIONS: &str = r#"fun add(a: Int, b: Int): Int = a + b
fun sub(a: Int, b: Int): Int = a - b
fun mul(a: Int, b: Int): Int = a * b
"#;

fn with_operations(body: &str) -> String {
    format!("{OPERATIONS}{body}")
}

/// 字符、整数、字符串与枚举主体；绑定后可多次调用。
#[test]
fn subject_when_selects_a_function_reference() {
    assert_both_native_entries(
        &with_operations(
            r#"enum class Op { Add, Sub, Mul }
fun byChar(op: Char, a: Int, b: Int): Int {
    val f = when (op) {
        '+' -> ::add
        '-' -> ::sub
        else -> ::mul
    }
    return f(a, b) + f(b, b)
}
fun byText(op: String, a: Int): Int {
    val f = when (op) {
        "add", "plus" -> ::add
        else -> ::sub
    }
    return f(a, 1)
}
fun byCase(op: Op, a: Int, b: Int): Int {
    val f = when (op) {
        Op.Add -> ::add
        Op.Sub -> ::sub
        Op.Mul -> ::mul
    }
    return f(a, b)
}
fun main() {
    println("${byChar('+', 5, 2)} ${byChar('-', 5, 2)} ${byChar('x', 5, 2)}")
    println("${byText("plus", 5)} ${byText("minus", 5)}")
    println("${byCase(Op.Add, 6, 3)} ${byCase(Op.Sub, 6, 3)} ${byCase(Op.Mul, 6, 3)}")
}
"#,
        ),
        b"11 3 14\n6 4\n9 3 18\n",
    );
}

/// 主体只求值一次，选择器自上而下，未选中的臂不执行；提前返回的臂不参与汇合。
#[test]
fn subject_is_evaluated_once_and_only_the_selected_arm_runs() {
    assert_both_native_entries(
        &with_operations(
            r#"fun trace(label: String, value: Int): Int { println(label); return value }
fun choose(code: Int): Int {
    val f = when (trace("subject", code)) {
        trace("one", 1) -> { println("arm add"); ::add }
        trace("two", 2) -> { println("arm sub"); ::sub }
        else -> return -1
    }
    println("call")
    return f(8, 3)
}
fun main() {
    println("${choose(1)}")
    println("${choose(2)}")
    println("${choose(3)}")
}
"#,
        ),
        b"subject\none\narm add\ncall\n11\nsubject\none\ntwo\narm sub\ncall\n5\nsubject\none\ntwo\n-1\n",
    );
}

/// 拒绝对照：各臂捕获不同环境时布局不同，不合并、不擦除（ADR-0034 §4）。
#[test]
fn arms_with_different_closure_layouts_stay_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"fun main() {
    val a = 1
    val b = 2
    val code = 1
    val f: (Int) -> Int = when (code) {
        1 -> ({ x -> x + a })
        else -> ({ x -> x + b })
    }
    println("${f(1)}")
}
"#,
    )
    .expect("source write");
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
