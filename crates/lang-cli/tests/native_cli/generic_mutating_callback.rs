//! E3 对账：可变捕获回调（修改外层标量 `var`）交给泛型函数与 `koven.algorithms` 扩展。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// 真实标准库导入：`List`／`Array`／`MutableList`／`MutableMap` 的 `forEach` 与 `forEachIndexed`
/// 都按调用点私有化 worker，捕获以借用传入，回调写回的值在调用后可见。
#[test]
fn stdlib_extension_callbacks_mutate_captured_locals() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    var sum = 0
    var count = 0
    var last = 'x'
    val xs = listOf(1, 2, 3)
    xs.forEach { x -> sum = sum + x }
    val arr = arrayOf(10, 20)
    arr.forEach { x -> sum = sum + x }
    var ml = mutableListOf(100)
    ml.forEach { x -> sum = sum + x }
    xs.forEachIndexed { i, x -> count = count + i * x }
    val cs = listOf('a', 'b')
    cs.forEach { c -> last = c }
    var m = mutableMapOf<String, Int>()
    m.put("a", 1000)
    m.put("b", 2000)
    m.forEach { k, v -> sum = sum + v }
    println("${sum} ${count} ${last}")
}
"#,
        b"3136 8 b\n",
    );
}

/// 已知限制页原条目原样：临时 receiver 上的 `forEach`，回调体多条语句。
#[test]
fn temporary_receiver_for_each_with_multi_statement_callback() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    var sum = 0
    var calls = 0
    listOf(1, 2, 3).forEach { x ->
        sum = sum + x
        calls = calls + 1
    }
    println("${sum} ${calls}")
}
"#,
        b"6 3\n",
    );
}

/// 用户泛型函数：按实例替换类型实参后的私有 worker；调用顺序体现在累加结果里。
#[test]
fn user_generic_functions_take_mutating_callbacks() {
    assert_both_native_entries(
        r#"fun <T> each(xs: List<T>, f: (T) -> Unit) {
    for (x in xs) { f(x) }
}
fun <A, B> both(a: A, b: B, f: (A, B) -> Unit) {
    f(a, b)
    f(a, b)
}
fun main() {
    var sum = 0
    var big = 0L
    var seen = false
    each(listOf(1, 2, 3)) { x -> sum = sum * 10 + x }
    each(listOf(5L, 7L)) { y -> big = big + y }
    both(4, true) { a, b -> sum = sum + a; seen = b }
    println("${sum} ${big} ${seen}")
}
"#,
        b"131 12 true\n",
    );
}

/// 有标量返回值的可变捕获回调：调用方与私有 worker 之间按普通直接调用交换返回值；
/// 泛型累加器以 `own` 交接（用户自写的 fold 形状，回调直接调用、不经转交）。
#[test]
fn value_returning_mutating_callbacks_exchange_scalar_results() {
    assert_both_native_entries(
        r#"fun <T, R : Copyable> fold2(xs: List<T>, own initial: R, operation: (own R, T) -> R): R {
    var acc = initial
    for (x in xs) { acc = operation(acc, x) }
    return acc
}
fun count(xs: List<Int>, keep: (Int) -> Boolean): Int {
    var n = 0
    for (x in xs) { if (keep(x)) { n = n + 1 } }
    return n
}
fun main() {
    var calls = 0
    var seen = 0L
    val total = fold2(listOf(1, 2, 3), 10) { acc, x -> calls = calls + 1; acc + x }
    val kept = count(listOf(1, 5, 9)) { x -> seen = seen + 1L; x > 3 }
    println("${total} ${calls} ${kept} ${seen}")
}
"#,
        b"16 3 2 3\n",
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
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}

/// 拒绝对照：捕获非标量（`String`）的可变回调不在借用 ABI 内，仍结构化拒绝。
#[test]
fn non_scalar_mutating_capture_stays_rejected() {
    assert_build_unsupported(
        r#"import koven.algorithms.*
fun main() { var log = ""; listOf(1, 2).forEach { x -> log = "${log}${x}" }; println(log) }
"#,
    );
}

/// 拒绝对照：有返回值且带前置实参、经内部 helper 转交的回调（`fold`）仍结构化拒绝。
#[test]
fn returning_forwarded_mutating_callback_stays_rejected() {
    assert_build_unsupported(
        r#"import koven.algorithms.fold
fun main() { var calls = 0; val total = listOf(1, 2).fold(0) { acc, x -> calls = calls + 1; acc + x }; println("${total} ${calls}") }
"#,
    );
}
