//! Guide 12 只读集合算法的真实标准源、双入口原生执行与借用边界。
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

/// `map` 的 `List<String>` 元素经标准库初始化闭包交付，`fold` 可变捕获调用计数。
#[test]
fn map_and_mutating_fold_run_natively() {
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
}

#[test]
fn unit_elements_preserve_argument_effects_and_index_evaluation() {
    assert_both_native_entries(
        r#"fun index(): Int { println("index"); return 0 }
fun visit(x: Unit): Int { println("visit"); return 3 }
fun main() {
    val xs = listOf(println("source"))
    val item = xs[index()]
    println("${visit(item)}")
    println("${visit(xs[index()])}")
    val callback: (Unit) -> Int = { x -> println("called"); 4 }
    println("${callback(println("argument"))}")
    val temporary = arrayOf(println("temporary"))[index()]
    println("${callback(temporary)}")
}
"#,
        b"source\nindex\nvisit\n3\nindex\nvisit\n3\nargument\ncalled\n4\ntemporary\nindex\ncalled\n4\n",
    );
}

#[test]
fn unit_element_arguments_are_present_when_passed_to_nullable_parameters() {
    assert_both_native_entries(
        r#"fun index(): Int { println("index"); return 0 }
fun take(x: Unit?) {
    if (x == null) { error("missing borrowed element") }
    println("borrow")
}
fun consume(own x: Unit?) {
    if (x == null) { error("missing owned element") }
    println("own")
}
fun main() {
    val xs = listOf(println("source"))
    take(xs[index()])
    consume(xs[index()])
    val callback: (Unit?) -> Unit = ::take
    callback(xs[index()])
    val consumeCallback: (own Unit?) -> Unit = ::consume
    consumeCallback(xs[index()])
    println("${xs.size}")
}
"#,
        b"source\nindex\nborrow\nindex\nown\nindex\nborrow\nindex\nown\n1\n",
    );
}

#[test]
fn unit_element_assignment_updates_nullable_presence_after_checking_the_index() {
    assert_both_native_entries(
        r#"fun index(): Int { println("index"); return 0 }
fun main() {
    val xs = listOf(println("source"))
    var item: Unit? = null
    if (item != null) { error("initially present") }
    item = xs[index()]
    if (item == null) { error("missing element") }
    println("${xs.size}")
}
"#,
        b"source\nindex\n1\n",
    );
}

#[test]
fn nullable_unit_branches_evaluate_only_the_selected_element_once() {
    assert_both_native_entries(
        r#"fun index(): Int { println("index"); return 0 }
fun take(x: Unit?) {
    if (x == null) { println("null") } else { println("present") }
}
fun select(xs: List<Unit>, present: Boolean) {
    var item: Unit? = null
    if (present) { val marker = println("selected") }
    item = if (present) xs[index()] else null
    take(item)
    take(if (present) { println("body"); xs[index()] } else null)
    item = when {
        present -> xs[index()]
        else -> null
    }
    take(item)
    take(when (present) {
        true -> xs[index()]
        else -> null
    })
}
fun main() {
    val xs = listOf(println("source"))
    select(xs, true)
    select(xs, false)
    println("${xs.size}")
}
"#,
        b"source\nselected\nindex\npresent\nbody\nindex\npresent\nindex\npresent\nindex\npresent\nnull\nnull\nnull\nnull\n1\n",
    );
}

#[test]
fn nullable_unit_joins_without_a_tail_expression_remain_structured_rejections() {
    for block in ["{ block { xs[0]; 1 } }", "{ val item = xs[0] }", "{}"] {
        assert_checked_but_native_unsupported(&format!(
            r#"fun choose(xs: List<Unit>, present: Boolean) {{
    var item: Unit? = null
    item = if (present) {block} else null
    if (item == null) {{ println("null") }}
}}
fun main() {{ choose(listOf(println("source")), true) }}
"#
        ));
    }
}

#[test]
fn unit_element_borrows_leave_the_container_field_in_its_owner() {
    assert_both_native_entries(
        r#"class Holder(val xs: List<Unit>)
fun index(): Int { println("index"); return 0 }
fun visit(item: Unit) { println("visit") }
fun main() {
    val h = Holder(listOf(println("source")))
    visit(h.xs[index()])
    val callback: (Unit) -> Unit = ::visit
    callback(h.xs[index()])
    println("${h.xs.size}")
}
"#,
        b"source\nindex\nvisit\nindex\nvisit\n1\n",
    );
}

#[test]
fn unit_arguments_keep_source_order_and_stop_before_dispatch_on_return() {
    assert_both_native_entries(
        r#"fun visit(left: Unit, own right: Unit) { println("visit") }
fun index(): Int { println("index"); return 0 }
fun direct() {
    val xs = arrayOf(println("source"))
    visit(right = println("right"), left = xs[index()])
    visit(left = xs[index()], right = return)
}
fun main() {
    direct()
    val callback: (Unit, Unit, Unit) -> Unit = { x, y, z -> println("unexpected") }
    callback(println("before"), return, println("after"))
}
"#,
        b"source\nright\nindex\nvisit\nindex\nbefore\n",
    );
}

#[test]
fn map_visits_each_unit_input_once_including_only_the_selected_view_range() {
    let source = r#"import koven.algorithms.*
fun main() {
    val xs = listOf(println("one"), println("two"))
    val values = xs.map { x -> println("lambda"); 4 }
    println("${values.size} ${values[1]} ${xs.size}")
}
"#;
    for constructor in ["listOf", "arrayOf", "mutableListOf"] {
        assert_both_native_entries(
            &source.replace("listOf", constructor),
            b"one\ntwo\nlambda\nlambda\n2 4 2\n",
        );
    }
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun visit(x: Unit): Int { println("visit"); return 3 }
fun main() {
    val xs = listOf(println("one"), println("two"))
    val part = xs.drop(1).map(::visit)
    val empty = xs.take(0).map(::visit)
    println("${part[0]} ${empty.size} ${xs.size}")
}
"#,
        b"one\ntwo\nvisit\n3 0 2\n",
    );
}

#[test]
fn map_explicit_unit_returns_keep_effects_and_exit_only_the_callback() {
    assert_both_native_entries(
        r#"import koven.algorithms.map
fun main() {
    val xs = listOf(println("one"), println("two"))
    val same = xs.map { x -> return x }
    val ys = same.map { x -> return println("body") }
    println("${same.size} ${ys.size} ${xs.size}")
}
"#,
        b"one\ntwo\nbody\nbody\n2 2 2\n",
    );
}

#[test]
fn map_unit_results_remain_usable_as_inputs_and_empty_lists_skip_the_callback() {
    assert_both_native_entries(
        r#"import koven.algorithms.map
fun visit(x: Unit) { println("visit") }
fun main() {
    val xs = listOf(1, 2)
    val us = xs.map { x -> println("item ${x}") }
    val ys = us.map { x -> visit(x) }
    val empty = listOf<Unit>().map { x -> println("unexpected") }
    println("${ys.size} ${empty.size}")
}
"#,
        b"item 1\nitem 2\nvisit\nvisit\n2 0\n",
    );
}

#[test]
fn by_value_unit_reference_delivers_the_completed_argument() {
    assert_both_native_entries(
        r#"fun visit(own x: Unit) { println("visit") }
fun main() {
    val callback: (own Unit) -> Unit = ::visit
    callback(println("input"))
}
"#,
        b"input\nvisit\n",
    );
}

#[test]
fn by_value_unit_lambda_keeps_index_effects_and_the_container() {
    assert_both_native_entries(
        r#"fun visit(x: Unit) { println("called") }
fun index(): Int { println("index"); return 0 }
fun main() {
    val xs = listOf(println("source"))
    val callback: (own Unit) -> Unit = { x -> visit(x) }
    callback(xs[index()])
    callback(listOf(println("temporary"))[index()])
    println("${xs.size}")
}
"#,
        b"source\nindex\ncalled\ntemporary\nindex\ncalled\n1\n",
    );
}

#[test]
fn by_value_unit_arguments_short_circuit_before_dispatch() {
    assert_both_native_entries(
        r#"fun first() {
    val f: (Unit, own Unit) -> Unit = { x, y -> println("unexpected") }
    f(return, println("skipped"))
}
fun second() {
    val f: (Unit, own Unit) -> Unit = { x, y -> println("unexpected") }
    f(println("before"), return)
}
fun main() {
    first()
    second()
    println("done")
}
"#,
        b"before\ndone\n",
    );
}

#[test]
fn by_value_unit_callback_passes_through_a_shared_parameter() {
    assert_both_native_entries(
        r#"fun relay(f: (own Unit) -> Unit) { f(println("input")) }
fun visit(own u: Unit) { println("called") }
fun main() { relay(::visit) }
"#,
        b"input\ncalled\n",
    );
}

#[test]
fn by_value_unit_keeps_the_captured_resource_until_closure_cleanup() {
    assert_both_native_entries(
        r#"class Marker(val text: String) { deinit() { println("dropped") } }
fun visit(x: Unit) { println("visit") }
fun main() {
    val marker = Marker("capture")
    val f: move (own Unit) -> Unit = move { u -> println(marker.text); visit(u) }
    f(println("input"))
    println("after")
}
"#,
        b"input\ncapture\nvisit\nafter\ndropped\n",
    );
}

#[test]
fn move_closure_borrows_unit_after_the_index_operand_runs() {
    assert_both_native_entries(
        r#"fun visit(x: Unit) { println("called") }
fun main() {
    val f: (Unit) -> Unit = move { x -> visit(x) }
    f(listOf(println("source"))[0])
}
"#,
        b"source\ncalled\n",
    );
}

#[test]
fn move_closure_keeps_its_owner_when_a_unit_argument_borrows_it() {
    assert_both_native_entries(
        r#"class Marker(val text: String) { deinit() { println("drop") } }
fun observe(g: move (Unit) -> Unit) { println("observe") }
fun visit(x: Unit) { println("visit") }
fun run(flag: Boolean) {
    val marker = Marker("capture")
    val f: move (Unit) -> Unit = move { x -> println(marker.text); visit(x) }
    f(observe(f))
    f(if (flag) observe(f) else return)
    println("done")
}
fun main() { run(false); run(true) }
"#,
        b"observe\ncapture\nvisit\ndrop\nobserve\ncapture\nvisit\nobserve\ncapture\nvisit\ndone\ndrop\n",
    );
}

/// 原始教程限制例。闭包持有独占借用直到同步调用结束，视图起点是第二个元素。
#[test]
fn mutating_list_callback_visits_the_selected_view() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
  val xs = listOf(1, 2, 3)
  var calls = 0
  val ys = xs.drop(1).map { x ->
      calls = calls + 1
      x * 2
  }
  println("${ys[0]} ${ys[1]} ${calls}")
}
"#,
        b"4 6 2\n",
    );
}

/// 教程的数组计数例和可变列表对照，两个入口使用同一份源码。
#[test]
fn mutating_sequence_map_runs_the_counter_examples() {
    let source = r#"import koven.algorithms.*
fun main() {
  val xs = arrayOf(2, 3)
  var calls = 0
  val ys = xs.map { x ->
      calls = calls + 1
      x * 2
  }
  println("${ys[0]} ${ys[1]} ${calls}")
}
"#;
    for (factory, mutation) in [("arrayOf", "xs[0] = x"), ("mutableListOf", "xs.add(x)")] {
        let program = source.replace("arrayOf", factory);
        assert_both_native_entries(&program, b"4 6 2\n");
        // 捕获计数器的写权限不适用于共享借用的接收者。
        let conflict = program
            .replace("val xs", "var xs")
            .replace("x * 2", &format!("{mutation}\n      x * 2"));
        assert_rejected_with(&conflict, "L0135");
    }
}

#[test]
fn mutating_sequence_map_returns_independent_lists_and_releases_the_sources() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    var a = arrayOf(7, 2)
    var b = mutableListOf(3, 6)
    var trace = 0
    val factor = 10
    val first = a.map { x -> trace = trace * factor + x; trace }
    a[0] = 9
    val second = b.map { x -> trace = trace * factor + x; trace }
    b.add(8)
    val emptyA = arrayOf<Int>().map { x -> trace = trace + 1; x }
    val emptyB = mutableListOf<Int>().map { x -> trace = trace + 1; x }
    trace = trace + 1
    println("${first[0]} ${first[1]} ${second[0]} ${second[1]}")
    println("${emptyA.size} ${emptyB.size} ${a[0]} ${b[2]} ${trace}")
}
"#,
        b"7 72 723 7236\n0 0 9 8 7237\n",
    );
}

/// 同步映射回调内支持使用复合赋值更新局部 Int 计数器（List、View、Array、MutableList）。
#[test]
fn mutating_sequence_map_supports_compound_assignment_counters() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val xs = listOf(1, 2, 3)
    var calls = 0
    val a = xs.map { x -> calls += 1; x * 2 }
    val b = xs.drop(1).map { x -> calls += 2; x * 3 }
    val c = arrayOf(2, 3).map { x -> calls *= 2; x + calls }
    val d = mutableListOf(4, 5).map { x -> calls -= 1; x + calls }
    println("${a[0]} ${a[1]} ${a[2]} | ${b[0]} ${b[1]} | ${c[0]} ${c[1]} | ${d[0]} ${d[1]} | ${calls}")
}
"#,
        b"2 4 6 | 6 9 | 16 31 | 31 31 | 26\n",
    );
}

/// 同步映射回调支持通用标量输入、输出与独占捕获（如 Long、Double、Boolean 及异型映射）。
#[test]
fn mutating_sequence_map_supports_general_scalar_elements_and_captures() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val longs = listOf(10L, 20L, 30L)
    var sum = 0L
    var anyLarge = false
    val flags = longs.drop(1).map { x ->
        sum += x
        if (x >= 25L) { anyLarge = true }
        x >= 25L
    }
    var acc = 1.5
    val scaled = arrayOf(2.0, 4.0).map { d ->
        acc = acc + d
        acc
    }
    var count = 0L
    val widened = mutableListOf(3, 5).map { n ->
        count += 1L
        n.toLong() + count
    }
    println("${flags[0]} ${flags[1]} ${sum} ${anyLarge}")
    println("${scaled[0]} ${scaled[1]} ${acc}")
    println("${widened[0]} ${widened[1]} ${count}")
}
"#,
        b"false true 50 true\n3.5 7.5 7.5\n4 7 2\n",
    );
}

#[test]
fn mutating_sequence_map_does_not_authorize_an_ordinary_borrow_formal() {
    for (ty, factory) in [("Array", "arrayOf"), ("MutableList", "mutableListOf")] {
        let source = r#"fun map(xs: TYPE<Int>, f: (Int) -> Int): List<Int> = List<Int>(xs.size) { i -> f(xs[i]) }
fun main() {
    var calls = 0
    val ys = map(FACTORY(2, 3)) { x -> calls = calls + 1; x * 2 }
    println("${ys[0]} ${calls}")
}
"#;
        assert_checked_but_native_unsupported(
            &source.replace("TYPE", ty).replace("FACTORY", factory),
        );
    }
}

#[test]
fn mutating_list_callback_preserves_order_and_releases_the_counter() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val xs = listOf(1, 2, 3)
    val factor = 10
    var calls = 0
    val ys = xs.map { x ->
        calls = calls * factor + x
        calls
    }
    calls = calls + 1
    val empty = xs.take(0).map { x ->
        calls = calls + 1
        x
    }
    println("${ys[0]} ${ys[1]} ${ys[2]} ${empty.size} ${calls}")
}
"#,
        b"1 12 123 0 124\n",
    );
}

#[test]
fn mutating_list_callback_returns_owned_elements_from_direct_calls() {
    assert_both_native_entries(
        r#"fun collect(f: (Int) -> Int): List<Int> = listOf(f(2), f(3))
fun main() {
    var calls = 0
    val ys = collect { x ->
        calls = calls + 1
        x * 2
    }
    println("${ys[0]} ${ys[1]} ${calls}")
}
"#,
        b"4 6 2\n",
    );
}

/// 两个站点按相反顺序独占捕获同一对计数器，中间的普通闭包继续借用共享偏移。
#[test]
fn mutating_list_callback_keeps_each_sites_captures_and_the_ordinary_view() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val xs = listOf(5, 7, 13, 2)
    var a = 30
    var b = -1
    val step = 3
    val first = xs.drop(1).map { x ->
        a = a + step
        b = b + x
        a * 100 + b
    }
    val plain = xs.drop(2).map { x -> x + step }
    val second = xs.take(2).map { x ->
        b = b - step
        a = a + x
        b * 100 - a
    }
    println("${first[0]} ${first[1]} ${first[2]} ${plain[0]} ${plain[1]} ${second[0]} ${second[1]} ${a} ${b}")
}
"#,
        b"3306 3619 3921 16 5 1756 1449 51 15\n",
    );
}

#[test]
fn mutating_list_callback_uses_an_ordinary_same_shape_worker() {
    assert_both_native_entries(
        r#"fun collect(xs: List<Int>, f: (Int) -> Int): List<Int> = List<Int>(xs.size) { i -> f(xs[i]) }
fun main() {
    var calls = 0
    val ys = collect(listOf(2, 3)) { x -> calls = calls + 1; x * 2 }
    println("${ys[0]} ${ys[1]} ${calls}")
}
"#,
        b"4 6 2\n",
    );
}

/// 长度表达式先调用自己的普通初始化器，只有外层构造使用独占捕获。
#[test]
fn mutating_list_callback_keeps_the_size_initializer_ordinary() {
    assert_both_native_entries(
        r#"fun collect(xs: List<Int>, f: (Int) -> Int): List<Int> =
    List<Int>(List<Int>(xs.size) { i -> println("init"); i }.size) { i -> f(xs[i]) }
fun main() {
    var calls = 0
    val ys = collect(listOf(2, 3)) { x -> calls = calls + 1; x * 2 }
    println("${ys[0]} ${ys[1]} ${calls}")
}
"#,
        b"init\ninit\n4 6 2\n",
    );
}

/// 初始值来自同一份 SSA 值，独占捕获仍必须写回不同的局部槽。
#[test]
fn mutating_list_callback_materializes_distinct_copyable_roots() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val xs = listOf(2, 3)
    var a = 1
    var b = a
    val untouched = a
    val ys = xs.map { x -> a = a + x; b = b + 1; a + b }
    println("${ys[0]} ${ys[1]} ${a} ${b} ${untouched}")
    var c = 1
    val d = c
    val zs = xs.map { x -> c = c + x; c + d }
    println("${zs[0]} ${zs[1]} ${c} ${d}")
}
"#,
        b"5 9 6 3 1\n4 7 6 1\n",
    );
}

#[test]
fn mutating_list_callback_requires_an_inline_initializer_and_cannot_escape() {
    assert_checked_but_native_unsupported(
        r#"fun map(xs: List<Int>, f: (Int) -> Int): List<Int> {
    val g: (Int) -> Int = { i -> f(xs[i]) }
    return List<Int>(xs.size, g)
}
fun main() {
    var calls = 0
    val ys = map(listOf(2,3)) { x -> calls = calls + 1; x }
    println("${ys[0]} ${calls}")
}
"#,
    );
    // A computed element, another call, or a different index must not
    // acquire the private initializer proof from an otherwise identical type.
    for operand in [
        "xs[i]+1",
        "xs[idx(i)]",
        "xs[xs.size-i-1]",
        "xs.size",
        "xs[0]",
    ] {
        let source = r#"fun idx(i: Int): Int = i
fun collect(xs: List<Int>, f: (Int) -> Int): List<Int> = List<Int>(xs.size) { i -> f(OPERAND) }
fun main() {
    var calls = 0
    val ys = collect(listOf(2,3)) { x -> calls = calls + 1; x }
    println("${ys[0]} ${calls}")
}
"#;
        assert_checked_but_native_unsupported(&source.replace("OPERAND", operand));
    }
    assert_rejected_with(
        r#"fun escape(): (Int) -> Int {
    var calls = 0
    val f: (Int) -> Int = { x -> calls = calls + 1; x }
    return f
}
"#,
        "L0137",
    );
}

#[test]
fn view_map_borrows_each_selected_element_once_and_preserves_the_owner() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    val xs = listOf(1, 2, 3)
    val ys = xs.drop(1).map { it * 2 }
    println("${ys[1]}")
    val words = listOf("excluded", "red", "green", "blue")
    val mapped = words.drop(1).take(2).map { item ->
        println(item)
        "mapped ${item}"
    }
    println(mapped[0])
    println(mapped[1])
    println(words[1])
    val empty = words.take(0).map { item ->
        println(item)
        true
    }
    println("${empty.size}")
}
"#,
        b"6\nred\ngreen\nmapped red\nmapped green\nred\n0\n",
    );
}

#[test]
fn view_map_borrows_a_captured_offset_and_keeps_resource_drop_order() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
class Item(val n: Int) { deinit() { println("drop ${this.n}") } }
fun main() {
    val xs = listOf(Item(1), Item(2), Item(3))
    val offset = 10
    val ys = xs.drop(1).map { it.n + offset }
    println("${ys[0]} ${ys[1]}")
    val zs = xs.drop(1).map { Item(it.n + offset) }
    println("${zs.size}")
    println("${xs.size}")
}
"#,
        b"12 13\n2\n3\ndrop 13\ndrop 12\ndrop 3\ndrop 2\ndrop 1\n",
    );
}

#[test]
fn view_map_does_not_enable_user_indexing_or_view_captures() {
    assert_rejected_with(
        r#"import koven.algorithms.*
fun bad(v: View<Unit>): Unit = v[0]
"#,
        "L0165",
    );
    assert_rejected_with(
        r#"import koven.algorithms.*
fun bad(v: View<Int>): Int = v[0]
"#,
        "L0165",
    );
    assert_checked_but_native_unsupported(
        r#"import koven.algorithms.*
fun generated(v: View<Int>): List<Int> = List<Int>(v.size) { index -> v.size + index }
fun main() { val xs = listOf(7, 8); println("${generated(xs.take(2))[1]}") }
"#,
    );
}

#[test]
fn mutating_sequence_map_supports_floating_compound_assignment_accumulators() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun bump(inout acc: Double, step: Double) {
    acc += step
    acc *= 2.0
}
fun main() {
    val xs = listOf(1.5, 2.5, 4.0)
    var total = 0.0
    val ys = xs.drop(1).map { x ->
        total += x
        x * 2.0
    }
    var arr = Array<Float>(2) { i -> if (i == 0) 1.0f else 2.5f }
    var fsum = 0.0f
    val zs = arr.map { x ->
        fsum += x
        x + 0.5f
    }
    val ml = mutableListOf(0.5, 1.5)
    var msum = 1.0
    val ws = ml.map { x ->
        msum += x
        x >= 1.0
    }
    bump(&msum, 0.5)
    if (ys[0] == 5.0 && ys[1] == 8.0 && total == 6.5 && zs[0] == 1.5f && zs[1] == 3.0f && fsum == 3.5f && !ws[0] && ws[1] && msum == 7.0) {
        println("ok")
    }
}
"#,
        b"ok\n",
    );
}

#[test]
fn mutating_sequence_map_borrows_non_scalar_elements_with_deterministic_drop() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
import koven.text.byteLength
class Item(val n: Int) { deinit() { println("drop ${this.n}") } }
value class Pair(val a: Int, val b: Int)
fun main() {
    val items = listOf(Item(1), Item(2), Item(3))
    var itemSum = 0
    val scaled = items.drop(1).map { item ->
        itemSum += item.n
        item.n * 10
    }
    val words = listOf("a", "bc", "def")
    var wordTotal = 0
    val lens = words.map { w ->
        wordTotal += w.byteLength()
        w.byteLength()
    }
    var arr = Array<String>(2) { i -> if (i == 0) "hi" else "koven" }
    var arrSeen = 0
    val arrLens = arr.map { s ->
        arrSeen += 1
        s.byteLength()
    }
    val ml = mutableListOf("x", "yz")
    var mlChars = 0
    val mlLong = ml.map { s ->
        mlChars += s.byteLength()
        s.byteLength() > 1
    }
    val pairs = listOf(Pair(2, 3), Pair(4, 5))
    var pairSum = 0
    val sums = pairs.map { p ->
        val s = p.a + p.b
        pairSum += s
        s
    }
    println("${scaled[0]},${scaled[1]},${itemSum}")
    println("${lens[0]},${lens[1]},${lens[2]},${wordTotal}")
    println("${arrLens[0]},${arrLens[1]},${arrSeen}")
    println("${mlLong[0]},${mlLong[1]},${mlChars}")
    println("${sums[0]},${sums[1]},${pairSum}")
}
"#,
        b"20,30,5\n1,2,3,6\n2,5,2\nfalse,true,3\n5,9,14\ndrop 3\ndrop 2\ndrop 1\n",
    );
}

#[test]
fn mutating_sequence_map_supports_unit_returning_callbacks() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
import koven.text.byteLength
fun main() {
    val xs = listOf(1, 2, 3)
    var total = 0
    val us = xs.map { x -> total = total + x }
    var viewTotal = 0
    val vs = xs.drop(1).map { x -> viewTotal = viewTotal + x * 10 }
    val arr = arrayOf("hi", "koven")
    var arrLen = 0
    val aws = arr.map { s -> arrLen = arrLen + s.byteLength() }
    val ml = mutableListOf(4, 5)
    var mlTotal = 0
    val mws = ml.map { x -> mlTotal = mlTotal + x }
    println("${us.size},${total},${vs.size},${viewTotal},${aws.size},${arrLen},${mws.size},${mlTotal}")
}
"#,
        b"3,6,2,50,2,7,2,9\n",
    );
}

#[test]
fn mutating_sequence_map_supports_scalar_value_class_callbacks() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
value class Pair(val a: Int, val b: Int)
value class Wrap(val pair: Pair, val tag: Boolean)
fun main() {
    val xs = listOf(1, 2, 3)
    var seen = 0
    val ys = xs.map { x ->
        seen = seen + 1
        Pair(x, x + 10)
    }
    var ySum = 0
    for (p in ys) {
        ySum = ySum + p.a + p.b
    }
    var nestedSeen = 0
    val ws = xs.drop(1).map { x ->
        nestedSeen = nestedSeen + 1
        Wrap(Pair(x, x * 2), x == 2)
    }
    var wSum = 0
    for (w in ws) {
        wSum = wSum + w.pair.b
    }
    val arr = arrayOf(4, 5)
    var arrSeen = 0
    val ays = arr.map { x ->
        arrSeen = arrSeen + 1
        Pair(x, x - 1)
    }
    val ml = mutableListOf(6, 7)
    var mlSeen = 0
    val mys = ml.map { x ->
        mlSeen = mlSeen + 1
        Pair(x, x + 1)
    }
    println("${seen},${ys.size},${ySum},${nestedSeen},${ws.size},${wSum},${arrSeen},${ays.size},${mlSeen},${mys.size}")
}
"#,
        b"3,3,42,2,2,10,2,2,2,2\n",
    );
}
