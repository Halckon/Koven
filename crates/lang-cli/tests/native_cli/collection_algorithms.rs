//! SPEC-0980（Guide v0.91 只读集合算法批次 A）：`koven.algorithms` 的 `fold`、`contains`、`indexOf`
//! 经真实标准源在四种 receiver 上原生运行；`map` 与泛型被调方的可变捕获回调暂无 native ABI，
//! 必须以 UnsupportedNode 结构化失败（见已知限制页），前端合同与所有权诊断照常发布。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// 对单文件执行 `kovenc check`，返回 (退出码, stderr)。
fn check(program: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, program).expect("source write");
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    (
        checked.status.code(),
        String::from_utf8_lossy(&checked.stderr).into_owned(),
    )
}

fn assert_rejected_with(program: &str, diagnostic: &str) {
    let (code, stderr) = check(program);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(diagnostic),
        "expected {diagnostic}: {stderr}"
    );
}

/// 前端接受、但 native 尚无 ABI 的形状：check 通过，build 以 UnsupportedNode 失败而非静默误编。
fn assert_checked_but_native_unsupported(program: &str) {
    let (code, stderr) = check(program);
    assert_eq!(code, Some(0), "{stderr}");
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, program).expect("source write");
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

/// 四种 receiver 同签名：命中返回首个索引、未命中 `-1`、`View` 为相对偏移；空 receiver 的 fold 返回初值。
#[test]
fn fold_contains_and_index_of_run_on_every_receiver() {
    assert_both_native_entries(
        r#"import koven.algorithms.*

fun window(view: View<Int>): Unit {
    println("${view.indexOf(3)} ${view.indexOf(1)} ${view.contains(4)} ${view.fold(0) { acc, x -> acc * 10 + x }}")
}

fun main(): Unit {
    val l = listOf(1, 2, 3, 2)
    val m = mutableListOf(4, 5)
    val a = arrayOf(7, 8, 9)
    println("${l.fold(0L) { acc, x -> acc + x.toLong() }} ${m.fold(1) { acc, x -> acc * x }} ${a.fold(0) { acc, x -> acc + x }}")
    println("${l.contains(2)} ${l.contains(9)} ${l.indexOf(2)} ${l.indexOf(9)}")
    println("${m.contains(5)} ${m.indexOf(5)} ${a.indexOf(9)} ${a.contains(1)}")
    window(l.drop(1))
    val empty = listOf<Int>()
    println("${empty.fold(42) { acc, x -> acc + x }} ${empty.indexOf(1)} ${empty.contains(1)}")
}
"#,
        b"8 20 24\ntrue false 1 -1\ntrue 1 2 false\n1 -1 false 232\n42 -1 false\n",
    );
}

/// 元素以 Borrow 交付：MoveOnly 元素可读取、比较；Float/Double 按 IEEE 754 `==`，`NaN` 永不被包含。
#[test]
fn move_only_elements_are_borrowed_and_floats_follow_ieee_equality() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
import koven.text.byteLength

class Item(val n: Int)

fun main(): Unit {
    val words = listOf("a".clone(), "bc".clone())
    println("${words.indexOf("bc")} ${words.contains("z")} ${words.fold(0) { acc, w -> acc + w.byteLength() }}")
    val items = listOf(Item(1), Item(2))
    println("${items.fold(0) { acc, item -> acc + item.n }}")
    val nan = 0.0 / 0.0
    val d = arrayOf(1.5, nan)
    println("${d.contains(nan)} ${d.indexOf(nan)} ${d.indexOf(1.5)}")
    println(words[1])
}
"#,
        b"1 false 3\n3\nfalse -1 0\nbc\n",
    );
}

/// 回调按索引升序各调用一次；回调内 `return` 只结束本次回调，后续元素照常处理。
#[test]
fn fold_visits_in_order_and_callback_return_ends_only_that_call() {
    assert_both_native_entries(
        r#"import koven.algorithms.fold

fun main(): Unit {
    val l = listOf(1, 2, 3)
    val total = l.fold(0) { acc, x ->
        println("visit ${x}")
        if (x == 2) {
            return acc
        }
        acc + x
    }
    println("${total}")
}
"#,
        b"visit 1\nvisit 2\nvisit 3\n4\n",
    );
}

/// 回调内修改同一容器与 receiver 共享借用冲突（L0135）；Borrow 元素不能从 map 回调移出（L0133）。
#[test]
fn callbacks_cannot_mutate_the_receiver_or_move_borrowed_elements() {
    assert_rejected_with(
        r#"import koven.algorithms.fold
fun main(): Unit {
    var m = mutableListOf(1, 2)
    val total = m.fold(0) { acc, x ->
        m.add(x)
        acc + x
    }
}
"#,
        "L0135",
    );
    assert_rejected_with(
        r#"import koven.algorithms.map
fun main(): Unit {
    val s = listOf("a".clone(), "bc".clone())
    val ys = s.map { it }
}
"#,
        "L0133",
    );
}

/// `R : Copyable` 上界：String 累加器报 L0115；`T : Equatable` 上界：普通 class 元素报 L0161。
#[test]
fn bounds_reject_move_only_accumulators_and_non_equatable_elements() {
    assert_rejected_with(
        r#"import koven.algorithms.fold
fun main(): Unit {
    val l = listOf(1, 2)
    val joined = l.fold("".clone()) { acc, x -> acc }
}
"#,
        "L0115",
    );
    assert_rejected_with(
        r#"import koven.algorithms.contains
class Item(val n: Int)
fun main(): Unit {
    val items = listOf(Item(1))
    val probe = Item(1)
    println("${items.contains(probe)}")
}
"#,
        "L0161",
    );
}

/// `map`（`List<String>` 元素经标准库初始化闭包）与可变捕获 `fold` 都已原生运行；
/// `View.map` 要把视图捕获进闭包环境，仍以 UnsupportedNode 结构化拒绝（已知限制 `collection-map`）。
#[test]
fn map_and_mutating_fold_run_natively_but_view_map_is_refused() {
    assert_both_native_entries(
        r#"import koven.algorithms.map
import koven.algorithms.fold
import koven.text.byteLength
fun main(): Unit {
    val s = listOf("a".clone(), "bc".clone())
    val sizes: List<Int> = s.map { it.byteLength() }
    var calls = 0
    val total = listOf(1, 2).fold(0) { acc, x ->
        calls = calls + 1
        acc + x
    }
    println("${sizes.size} ${sizes[1]} ${total} ${calls}")
}
"#,
        b"2 2 3 2\n",
    );
    assert_checked_but_native_unsupported(
        r#"import koven.algorithms.*
fun main() { val xs = listOf(1, 2, 3); val ys = xs.drop(1).map { it * 2 }; println("${ys[1]}") }
"#,
    );
}
