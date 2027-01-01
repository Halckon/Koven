//! E3 对账：可变捕获回调（修改外层标量 `var`）交给泛型函数与 `koven.algorithms` 扩展。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use super::assert_both_native_entries;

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

/// SPEC-1573：可变回调也可捕获 `String`，每次调用替换并析构旧值。
#[test]
fn a_mutating_callback_captures_a_string() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() { var log = ""; listOf(1, 2).forEach { x -> log = "${log}${x}" }; println(log) }
"#,
        b"12\n",
    );
}

/// 真实标准库 `fold`：四种 receiver（`List`／`MutableList`／`Array`／`View`）的扩展把回调转交给
/// 私有 `foldElements`，按调用点逐层私有化；可变捕获计数、空 receiver 不调用回调、`Boolean` 累加器。
#[test]
fn stdlib_fold_forwards_mutating_callbacks_through_its_helper() {
    assert_both_native_entries(
        r#"import koven.algorithms.*

fun window(view: View<Int>): Int {
    var seen = 0
    val total = view.fold(0) { acc, x -> seen = seen + 1; acc * 10 + x }
    return total + seen * 1000
}

fun main(): Unit {
    var calls = 0
    var biggest = 0
    val l = listOf(1, 2, 3, 2)
    val m = mutableListOf(4, 5)
    val a = arrayOf(7, 8, 9)
    val s = l.fold(0L) { acc, x -> calls = calls + 1; if (x > biggest) { biggest = x }; acc + x.toLong() }
    val p = m.fold(1) { acc, x -> calls = calls + 1; acc * x }
    val q = a.fold(0) { acc, x -> calls = calls + 1; acc + x }
    println("${s} ${p} ${q} ${calls} ${biggest}")
    println("${window(l.drop(1))}")
    var none = 0
    val empty = listOf<Int>()
    println("${empty.fold(42) { acc, x -> none = none + 1; acc + x }} ${none}")
    var flips = 0
    val all = listOf(true, false, true).fold(true) { acc, b -> if (!b) { flips = flips + 1 }; acc && b }
    println("${all} ${flips}")
}
"#,
        b"8 20 24 9 3\n3232\n42 0\nfalse 1\n",
    );
}

/// 回调按元素从左到右调用：捕获的 `trace` 记录实际顺序，累加器同时得到 `0-1-2-3`。
#[test]
fn stdlib_fold_invokes_its_callback_in_element_order() {
    assert_both_native_entries(
        r#"import koven.algorithms.fold
fun main(): Unit {
    var trace = 0
    val r = listOf(1, 2, 3).fold(0) { acc, x -> trace = trace * 10 + x; acc - x }
    println("${r} ${trace}")
}
"#,
        b"-6 123\n",
    );
}

/// 用户自写的两层转交：每层既直接调用回调又把它转交给下一层，调用次数与结果都正确。
#[test]
fn user_helpers_forward_and_invoke_the_same_callback() {
    assert_both_native_entries(
        r#"fun leaf(xs: List<Int>, start: Int, step: (Int, Int) -> Int): Int {
    var acc = start
    for (x in xs) { acc = step(acc, x) }
    return acc
}
fun middle(xs: List<Int>, step: (Int, Int) -> Int): Int = leaf(xs, step(0, 100), step)
fun outer(xs: List<Int>, step: (Int, Int) -> Int): Int {
    val first = middle(xs, step)
    return first + step(first, 1000)
}
fun main(): Unit {
    var calls = 0
    val r = outer(listOf(1, 2)) { acc, x -> calls = calls + 1; acc + x }
    println("${r} ${calls}")
}
"#,
        b"1206 4\n",
    );
}

/// 拒绝对照：helper 把回调放进初始化闭包（保留到调用外）时不走转交，仍结构化拒绝。
#[test]
fn forwarded_callback_is_retained_by_a_helper_lambda() {
    assert_both_native_entries(
        r#"fun keep(xs: List<Int>, step: (Int) -> Int): Int {
    val ys = List<Int>(xs.size) { i -> step(xs[i]) }
    return ys[0]
}
fun outer(xs: List<Int>, step: (Int) -> Int): Int = keep(xs, step)
fun main(): Unit { var calls = 0; val r = outer(listOf(1, 2)) { x -> calls = calls + 1; x }; println("${r} ${calls}") }
"#,
        b"1 2\n",
    );
}

/// RCB07：单一同源 helper 直接转交，后接同一普通 Borrow List<Int> 名称。
#[test]
fn forwarded_callback_before_other_arguments_is_supported() {
    let source = r#"fun helper(step: (Int) -> Int, xs: List<Int>): Int { var t = 0; for (x in xs) { t = t + step(x) }; return t }
fun outer(xs: List<Int>, step: (Int) -> Int): Int = helper(step, xs)
fun main(): Unit { var calls = 0; val r = outer(listOf(1, 2)) { x -> calls = calls + 1; x }; println("${r} ${calls}") }
"#;
    assert_eq!(source.len(), 299);
    assert_both_native_entries(source, b"3 2\n");
    assert_both_native_entries(&source.replace("listOf(1, 2)", "listOf<Int>()"), b"0 0\n");
    assert_both_native_entries(&source.replace("listOf(1, 2)", "listOf(1)"), b"1 1\n");
    // SPEC-1570：私有 worker 证明不覆盖的转交写法改走持久根槽。
    for (from, to) in [
        ("helper(step, xs)", "helper(step, listOf(1, 2))"),
        ("step: (Int) -> Int", "step: (own Int) -> Int"),
        ("helper(step, xs)", "helper(step = step, xs = xs)"),
    ] {
        assert_both_native_entries(&source.replace(from, to), b"3 2\n");
    }
}

/// SPEC-1570：递归自转交与同一 helper 被转交两次都写同一个根槽。
#[test]
fn recursive_or_repeated_forwarding_updates_one_root() {
    assert_both_native_entries(
        r#"fun down(n: Int, step: (Int) -> Int): Int = if (n <= 0) 0 else step(n) + down(n - 1, step)
fun main(): Unit { var calls = 0; val r = down(3) { x -> calls = calls + 1; x }; println("${r} ${calls}") }
"#,
        b"6 3\n",
    );
    assert_both_native_entries(
        r#"fun twice(xs: List<Int>, step: (Int) -> Int): Int = once(xs, step) + once(xs, step)
fun once(xs: List<Int>, step: (Int) -> Int): Int { var t = 0; for (x in xs) { t = t + step(x) }; return t }
fun main(): Unit { var calls = 0; val r = twice(listOf(1, 2)) { x -> calls = calls + 1; x }; println("${r} ${calls}") }
"#,
        b"6 4\n",
    );
}

/// SPEC-1573：`fold` 回调也可捕获 `String`。
#[test]
fn stdlib_fold_callback_captures_a_string() {
    assert_both_native_entries(
        r#"import koven.algorithms.fold
fun main(): Unit { var log = ""; val r = listOf(1, 2).fold(0) { acc, x -> log = "${log}${x}"; acc + x }; println("${r} ${log}") }
"#,
        b"3 12\n",
    );
}

/// 可复制纯标量 `value class` 累加器在带独占捕获的 `fold` 中往返（含嵌套 `value class` 与多种容器）。
#[test]
fn stdlib_fold_with_mutating_callback_supports_scalar_value_class_accumulator() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
value class Stats(val sum: Int, val cnt: Int)
value class Summary(val stats: Stats, val max: Int)
fun main(): Unit {
    val xs = listOf(3, 1, 4, 2)
    var seen = 0
    val r = xs.fold(Stats(0, 0)) { acc, x ->
        seen += 1
        Stats(acc.sum + x, acc.cnt + 1)
    }
    var viewSeen = 0
    val s = xs.drop(1).fold(Summary(Stats(0, 0), 0)) { acc, x ->
        viewSeen += 1
        val nextMax = if (x > acc.max) x else acc.max
        Summary(Stats(acc.stats.sum + x, acc.stats.cnt + 1), nextMax)
    }
    var arrSeen = 0
    val a = arrayOf(5, 6).fold(Stats(0, 0)) { acc, x ->
        arrSeen += 1
        Stats(acc.sum + x, acc.cnt + 1)
    }
    println("${r.sum},${r.cnt},${seen}|${s.stats.sum},${s.stats.cnt},${s.max},${viewSeen}|${a.sum},${a.cnt},${arrSeen}")
}
"#,
        b"10,4,4|7,3,4,3|11,2,2\n",
    );
}

// TM06a retains the original List<Int> input and exact mutable Int capture;
// only the Copyable accumulator/callback/worker result changes.
#[test]
#[ignore = "TM06a public numeric forward, explicit serialized acceptance"]
fn tm06a_numeric_callback_results_on_both_native_entries() {
    let raw = r#"fun helper(step: (Int) -> Int, xs: List<Int>): Int { var t = 0; for (x in xs) { t = t + step(x) }; return t }
fun outer(xs: List<Int>, step: (Int) -> Int): Int = helper(step, xs)
fun main(): Unit { var calls = 0; val r = outer(listOf(1, 2)) { x -> calls = calls + 1; x }; println("${r} ${calls}") }
"#;
    assert_eq!(raw.len(), 299);
    for (result, zero, convert, expected) in [
        ("Long", "0L", "toLong", b"3 2\n".as_slice()),
        ("Float", "0.0f", "toFloat", b"3.0 2\n".as_slice()),
    ] {
        let text = raw
            .replace("step: (Int) -> Int", &format!("step: (Int) -> {result}"))
            .replace("): Int", &format!("): {result}"))
            .replace("var t = 0;", &format!("var t = {zero};"))
            .replace("; x };", &format!("; x.{convert}() }};"));
        assert_both_native_entries(&text, expected);
    }
}
