//! E3 四例本地批次（c98153cb，仅编译器补丁）的原样程序：逐字取自旧已知限制页，
//! 在真实标准库上经单文件与项目两个入口构建运行，逐字节断言输出。
use super::assert_both_native_entries;

/// 原样 `xs.map { it * 2 }`：标准库 `List.map` 的初始化闭包借用捕获 `transform` 函数值。
#[test]
fn original_collection_map_runs_natively() {
    assert_both_native_entries(
        r#"import koven.algorithms.map
fun main() { val xs = listOf(1, 2, 3); val ys = xs.map { it * 2 }; println("${ys[2]}") }
"#,
        b"6\n",
    );
}

/// 原样 `forEach` 可变捕获：回调写回外层 `var`。
#[test]
fn original_generic_mutating_closure_runs_natively() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() { var sum = 0; listOf(1, 2, 3).forEach { x -> sum = sum + x }; println("${sum}") }
"#,
        b"6\n",
    );
}

/// 原样泛型 `MutableMap` 形参：`m.forEach` 经泛型 Map 查询形参。
#[test]
fn original_map_algorithms_runs_natively() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() { var m = mutableMapOf<String, Int>(); m.put("a", 1); m.forEach { k, v -> println(k) } }
"#,
        b"a\n",
    );
}

/// 原样嵌套捕获：`forEach` 回调内的 `count` lambda 捕获外层回调形参 `x`。
#[test]
fn original_nested_capturing_lambda_runs_natively() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() { val xs = listOf(1, 2); xs.forEach { x -> println("${xs.count { y -> y <= x }}") } }
"#,
        b"1\n2\n",
    );
}

/// 扩展验收：`List`／`Array`／`MutableList` 的 `map`（含 `String` 元素）与回调内两个嵌套捕获 lambda。
#[test]
fn map_receivers_and_nested_captures_run_natively() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
import koven.text.byteLength
fun main(): Unit {
    val xs = listOf(1, 2, 3)
    val a = arrayOf(4, 5)
    var ml = mutableListOf(6)
    val ys = xs.map { it * 2 }
    val zs = a.map { x -> x + 100 }
    val ws = ml.map { x -> x - 1 }
    val names = listOf("a".clone(), "bcd".clone()).map { it.byteLength() }
    println("${ys[0]} ${ys[2]} ${zs[1]} ${ws[0]} ${names[1]} ${ys.size}")
    xs.forEach { x -> println("${xs.count { y -> y <= x }} ${a.any { z -> z > x + 2 }}") }
}
"#,
        b"2 6 105 5 3 3\n1 true\n2 true\n3 false\n",
    );
}
