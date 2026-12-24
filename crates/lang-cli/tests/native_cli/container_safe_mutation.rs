//! SPEC-1328：会因下标或空列表而 abort 的可变成员，各有一个不 abort 的版本，且无需 import。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

/// 命中时移出元素并交付所有权；越界（含负下标）与空列表返回 `null`，容器不变。
#[test]
fn removals_deliver_the_element_or_null_and_leave_the_list_unchanged_on_failure() {
    assert_both_native_entries(
        r#"class Res(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
fun main(): Unit {
    var xs: MutableList<Int> = mutableListOf(1, 2, 3, 4)
    println("${xs.removeAtOrNull(1) ?: -1} ${xs.removeAtOrNull(3) ?: -1} ${xs.removeAtOrNull(-1) ?: -1} ${xs.size}")
    println("${xs.removeFirstOrNull() ?: -1} ${xs.removeLastOrNull() ?: -1} ${xs.removeFirstOrNull() ?: -1}")
    println("${xs.removeFirstOrNull() ?: -1} ${xs.removeLastOrNull() ?: -1} ${xs.size}")
    var owned: MutableList<Res> = mutableListOf(Res(1), Res(2))
    val taken = owned.removeAtOrNull(0)
    if (taken != null) { println("taken ${taken.id}") }
    val missing = owned.removeAtOrNull(1)
    println("${missing == null} ${owned.size}")
    println("end")
}
"#,
        b"2 -1 -1 3\n1 4 3\n-1 -1 0\ntaken 1\ntrue 1\nend\ndrop 1\ndrop 2\n",
    );
}

/// 越界时元素原样交还且只析构一次；`index == size` 是合法的末尾插入。
#[test]
fn a_rejected_insertion_returns_the_element_to_the_caller() {
    assert_both_native_entries(
        r#"class Res(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
fun report(outcome: Result<Unit, Res>): Unit {
    when (outcome) {
        is Ok -> { println("inserted") }
        is Err -> { println("returned ${outcome.error.id}") }
    }
}
fun main(): Unit {
    var xs: MutableList<Res> = mutableListOf(Res(1))
    report(xs.tryInsertAt(2, Res(8)))
    report(xs.tryInsertAt(-1, Res(9)))
    report(xs.tryInsertAt(1, Res(2)))
    println("size ${xs.size}")
}
"#,
        b"returned 8\ndrop 8\nreturned 9\ndrop 9\ninserted\nsize 2\ndrop 2\ndrop 1\n",
    );
}

/// 泛型体把 `T` 当作 `MoveOnly` 规划；代入可复制元素后结果整体可复制，同样必须能构建。
#[test]
fn insertion_accepts_copyable_and_nullable_elements() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)
enum class Color { Red, Blue }
fun main(): Unit {
    var xs: MutableList<Int> = mutableListOf(1)
    val inserted = xs.tryInsertAt(xs.size, 5)
    val rejected = xs.tryInsertAt(9, 7)
    when (rejected) {
        is Ok -> { println("ok") }
        is Err -> { println("returned ${rejected.error}") }
    }
    println("${xs.size} ${xs[1]}")
    var points: MutableList<Point> = mutableListOf()
    val point = points.tryInsertAt(0, Point(3, 4))
    val stored = points[0]
    println("${points.size} ${stored.y}")
    var colors: MutableList<Color> = mutableListOf(Color.Red)
    val color = colors.tryInsertAt(5, Color.Blue)
    println("${colors.size}")
    var maybe: MutableList<Int?> = mutableListOf(null)
    val value: Int? = 2
    val nullable = maybe.tryInsertAt(1, value)
    println("${maybe.size}")
}
"#,
        b"returned 7\n2 5\n1 4\n1\n2\n",
    );
}

/// owned 链的惰性位置：前一项命中时后面的移除不得发生，容器保持不变。
#[test]
fn a_skipped_removal_in_an_owned_chain_leaves_the_list_unchanged() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    var xs: MutableList<String> = mutableListOf("a" + "b", "c" + "d")
    var ys: MutableList<String> = mutableListOf("x" + "y")
    val first = ys.removeFirstOrNull() ?: xs.removeLastOrNull() ?: "none"
    println("${first} ${xs.size}")
    val second = ys.removeFirstOrNull() ?: xs.removeLastOrNull() ?: "none"
    println("${second} ${xs.size}")
}
"#,
        b"xy 2\ncd 1\n",
    );
}

/// 任一下标越界都不交换；字段与 `inout` 泛型形参同样可作 receiver。
#[test]
fn swaps_and_removals_accept_arrays_fields_and_generic_inout_parameters() {
    assert_both_native_entries(
        r#"class Bucket(var items: MutableList<Int>)
fun <T> drain(inout xs: MutableList<T>): Int {
    var count = 0
    loop {
        val item = xs.removeFirstOrNull()
        if (item == null) { return count }
        count += 1
    }
}
fun main(): Unit {
    var array = arrayOf(1, 2, 3)
    println("${array.swapOrNull(0, 3) == null} ${array.swapOrNull(-1, 0) == null} ${array[0]}")
    println("${array.swapOrNull(0, 2) == null} ${array[0]} ${array[2]}")
    var bucket = Bucket(mutableListOf(4, 5, 6))
    println("${bucket.items.swapOrNull(0, 2) == null} ${bucket.items.swapOrNull(0, 9) == null} ${bucket.items[0]}")
    println("${drain<Int>(&bucket.items)} ${bucket.items.size}")
}
"#,
        b"true true 1\nfalse 3 1\nfalse true 6\n3 0\n",
    );
}

/// 「取一个，没有就用默认值」是这些成员最常见的写法。左侧会改写容器，因此只求值一次，
/// 且对任何 `inout` 调用都成立，不只是内建成员。
#[test]
fn elvis_accepts_a_call_that_exclusively_borrows_its_receiver_or_argument() {
    assert_both_native_entries(
        r#"class Plain(val id: Int)
class Bucket(var items: MutableList<Int>)
class Counter(var n: Int) {
    inout fun next(): Int? {
        this.n = this.n + 1
        if (this.n > 2) { return null }
        return this.n
    }
}
fun <T> take(inout xs: MutableList<T>): T? {
    if (xs.size == 0) { return null }
    return xs.removeFirst()
}
fun main(): Unit {
    var bucket = Bucket(mutableListOf(1))
    println("${bucket.items.removeFirstOrNull() ?: -1} ${bucket.items.removeFirstOrNull() ?: -1}")
    var counter = Counter(1)
    println("${counter.next() ?: 0} ${counter.next() ?: 0}")
    var xs: MutableList<Int> = mutableListOf(3)
    println("${take<Int>(&xs) ?: 0} ${take<Int>(&xs) ?: 0}")
    var words: MutableList<String> = mutableListOf("a" + "b")
    val word = words.removeLastOrNull() ?: "none"
    val absent = words.removeLastOrNull() ?: "none"
    println("${word} ${absent}")
    var plain: MutableList<Plain> = mutableListOf(Plain(4))
    val first = plain.removeAtOrNull(0) ?: Plain(9)
    val second = plain.removeAtOrNull(0) ?: Plain(9)
    println("${first.id} ${second.id}")
    var rest: MutableList<Int> = mutableListOf(5, 6)
    var sum = 0
    loop {
        val item = rest.removeFirstOrNull() ?: break
        sum += item
    }
    println("${sum}")
}
"#,
        b"1 -1\n2 0\n3 0\nab none\n4 9\n11\n",
    );
}

/// 忽略 `tryInsertAt` 的结果会静默丢掉元素，因此必须处理；其余 receiver 规则与原成员相同。
#[test]
fn unused_insertion_results_and_immutable_receivers_are_rejected() {
    let directory = TestDirectory::create();
    for (name, body, code) in [
        (
            "unused",
            "var xs: MutableList<Int> = mutableListOf(1); xs.tryInsertAt(0, 2)",
            "error[L0171]",
        ),
        (
            "immutable",
            "val xs: MutableList<Int> = mutableListOf(1); val x = xs.removeAtOrNull(0)",
            "error[L0134]",
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, format!("fun main(): Unit {{ {body} }}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(code),
            "{name}: {stderr}"
        );
    }
}
