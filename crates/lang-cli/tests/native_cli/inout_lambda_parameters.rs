//! SPEC-0912：lambda 与 callable view 的 `inout` 参数（Guide 03/07 的 `(inout T) -> R`）。
//! thunk 以独占借用接收调用点 `&place`，体内写入直接作用于调用方 place。
use super::assert_both_native_entries;

/// 整数 inout：带捕获的 lambda 逐次累加；体内再把 inout 参数转交给 inout 函数。
#[test]
fn integer_inout_lambda_writes_back_on_each_call() {
    assert_both_native_entries(
        r#"
fun twice(body: (inout Int) -> Unit): Int {
    var n = 1
    body(&n)
    body(&n)
    return n
}
fun scale(inout n: Int): Unit { n = n * 10 }
fun main(): Unit {
    val step = 3
    println("${twice { n -> n = n + step }}")
    println("${twice { n -> scale(&n) }}")
    val add: (inout Int) -> Unit = { n -> n = n + 5 }
    var x = 1
    add(&x)
    add(&x)
    println("${x}")
}
"#,
        b"7\n100\n11\n",
    );
}

/// 类 inout：体内调用 inout 方法；体内整体替换时旧值立即析构，新值由调用方持有到作用域结束。
#[test]
fn class_inout_lambda_mutates_and_replaces_the_caller_place() {
    assert_both_native_entries(
        r#"
class Counter(private var n: Int) {
    inout fun bump(): Unit { this.n = this.n + 1 }
    borrow fun get(): Int = this.n
}
class Tag(val id: Int) {
    deinit() { println("drop") }
}
fun count(body: (inout Counter) -> Unit): Int {
    var counter = Counter(0)
    body(&counter)
    return counter.get()
}
fun swap(body: (inout Tag) -> Unit): Unit {
    var tag = Tag(1)
    body(&tag)
    println("holding ${tag.id}")
}
fun main(): Unit {
    println("${count { c -> c.bump()
        c.bump() }}")
    swap { t -> t = Tag(2) }
    println("end")
}
"#,
        b"2\ndrop\nholding 2\ndrop\nend\n",
    );
}
