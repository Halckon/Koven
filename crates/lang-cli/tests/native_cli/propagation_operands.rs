//! SPEC-0909：`?` 失败边结束外层调用的待定实参借用与活动视图（V1 验收程序 expr_eval）。
//! 失败边与 `return` 一样结束它们；成功边继续持有，所以每个 owner 在所有路径上恰好析构一次。
use super::assert_both_native_entries;

#[test]
fn propagated_string_argument_is_kept_until_dispatch_or_later_failure() {
    let source = r#"class Guard { deinit() { println("closed") } }
fun part(index: Int, stop: Int): Result<String, String> {
    println("part ${index}")
    if (index == stop) { return Err("bad ${index}") }
    return Ok("v${index}")
}
fun join(a: String, b: String): String { println("join"); return a + b }
fun format(stop: Int): Result<String, String> {
    val guard = Guard()
    return Ok(join(part(1, stop)?, part(2, stop)?))
}
fun show(stop: Int): Unit {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(1); show(2) }
"#;
    let expected = "part 1\npart 2\njoin\nclosed\nv1v2\npart 1\nclosed\nbad 1\npart 1\npart 2\nclosed\nbad 2\n";
    assert_both_native_entries(source, expected.as_bytes());
    let interpolated = source.replace("part(2, stop)?", r#""=${part(2, stop)?}""#);
    assert_both_native_entries(&interpolated, expected.replace("v1v2", "v1=v2").as_bytes());
}

/// 实参从左到右求值，按名字交付。失败使方法停止派发，并按定义的逆序清理接收者和外层资源。
#[test]
fn method_propagation_keeps_the_receiver_until_argument_cleanup() {
    let source = r#"class Guard { deinit() { println("closed") } }
class Joiner {
    fun join(a: String, b: String): String { println("join"); return a + b }
    deinit() { println("drop joiner") }
}
fun part(i: Int, stop: Int): Result<String, String> {
    println("part ${i}")
    if (i == stop) return Err("bad ${i}")
    return Ok("v${i}")
}
fun format(stop: Int): Result<String, String> {
    val guard = Guard()
    val j = Joiner()
    return Ok(j.join(part(1, stop)?, part(2, stop)?))
}
fun show(stop: Int) {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { show(0); show(1); show(2) }
"#;
    let expected = concat!(
        "part 1\npart 2\njoin\ndrop joiner\nclosed\nv1v2\n",
        "part 1\ndrop joiner\nclosed\nbad 1\n",
        "part 1\npart 2\ndrop joiner\nclosed\nbad 2\n",
    );
    assert_both_native_entries(source, expected.as_bytes());
    let named = source.replace(
        "j.join(part(1, stop)?, part(2, stop)?)",
        "j.join(b = part(1, stop)?, a = part(2, stop)?)",
    );
    assert_both_native_entries(&named, expected.replace("v1v2", "v2v1").as_bytes());
    let literal = source.replace("part(1, stop)?", r#""first""#);
    // 括号是完整实参的一部分，常量的临时值仍由括号内的 FIRST 物化。
    let grouped = format!(
        "const val FIRST: String = \"first\"\n{}",
        source.replace("part(1, stop)?", "(FIRST)")
    );
    let expected_first = concat!(
        "part 2\njoin\ndrop joiner\nclosed\nfirstv2\n",
        "part 2\njoin\ndrop joiner\nclosed\nfirstv2\n",
        "part 2\ndrop joiner\nclosed\nbad 2\n",
    );
    assert_both_native_entries(&literal, expected_first.as_bytes());
    assert_both_native_entries(&grouped, expected_first.as_bytes());
}

#[test]
fn propagation_in_a_later_argument_releases_its_temporary_iteration_before_dispatch() {
    assert_both_native_entries(
        r#"class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun part(index: Int, stop: Int): Result<String, String> {
    println("part ${index}")
    if (index == stop) { return Err("bad ${index}") }
    return Ok("v${index}")
}
fun join(a: String, b: String): String { println("join"); return a + b }
fun format(stop: Int): Result<String, String> {
    val guard = Item(9)
    return Ok(join(part(1, stop)?, if (stop != 4) {
        for (item in listOf(Item(2), Item(3))) {
            val body = Item(8)
            if (stop == 5 && item.id == 2) { continue }
            if (stop == 6) { return Err("early") }
            val text = part(item.id, stop)?
            println(text)
            if (stop == 7) { break }
        }
        "ok"
    } else "skip"))
}
fun show(stop: Int): Unit {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(1); show(2); show(3); show(4); show(5); show(6); show(7) }
"#,
        b"part 1\npart 2\nv2\ndrop 8\npart 3\nv3\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\ndrop 9\nbad 1\npart 1\npart 2\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nbad 2\n\
          part 1\npart 2\nv2\ndrop 8\npart 3\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nbad 3\n\
          part 1\njoin\ndrop 9\nv1skip\n\
          part 1\ndrop 8\npart 3\nv3\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nearly\n\
          part 1\npart 2\nv2\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n",
    );
}

#[test]
fn propagation_in_sequential_iteration_cleans_body_then_source_then_outer_scope() {
    let source = r#"class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun read(item: Item, stop: Int): Result<Int, String> {
    println("read ${item.id}")
    if (item.id == stop) { return Err("bad ${item.id}") }
    return Ok(item.id + 10)
}
fun scan(stop: Int): Result<String, String> {
    val outer = Item(90)
    for (item in listOf(Item(1), Item(2), Item(3))) {
        val first = Item(70)
        val last = Item(80)
        val n = read(item, stop)?
        println("kept ${item.id}=${n}")
    }
    return Ok("done")
}
fun show(stop: Int): Unit {
    val result = scan(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(2) }
"#;
    let expected = b"read 1\nkept 1=11\ndrop 80\ndrop 70\nread 2\nkept 2=12\ndrop 80\ndrop 70\n\
        read 3\nkept 3=13\ndrop 80\ndrop 70\ndrop 3\ndrop 2\ndrop 1\ndrop 90\ndone\n\
        read 1\nkept 1=11\ndrop 80\ndrop 70\nread 2\ndrop 80\ndrop 70\n\
        drop 3\ndrop 2\ndrop 1\ndrop 90\nbad 2\n";
    for provider in ["listOf", "arrayOf", "mutableListOf"] {
        assert_both_native_entries(&source.replace("listOf", provider), expected);
    }
}

/// 同一实参表中的两个 `?`：第二个失败时，已借给外层调用的 `r` 先结束借用再析构一次。
#[test]
fn second_propagation_in_one_argument_list_ends_the_pending_call_loans() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun pick(k: Int): Result<Int, String> = if (k < 0) Err("neg ${k}") else Ok(k)
fun use(r: Res, a: Int, b: Int): Int = r.id + a + b
fun f(x: Int, y: Int): Result<Int, String> {
    val r = Res(9)
    return Ok(use(r, pick(x)?, pick(y)?))
}
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok ${r.success}"); is Err -> println("err " + r.error) } }
fun main(): Unit { show(f(1, 2)); show(f(1, -2)); show(f(-1, 2)) }
"#,
        b"drop 9\nok 12\ndrop 9\nerr neg -2\ndrop 9\nerr neg -1\n",
    );
}

/// 借用 enum 的 `is` 臂内对 Box 字段投影调用 `?`：失败边结束臂内视图，递归求值不提前析构。
#[test]
fn propagation_inside_a_borrowed_case_arm_ends_its_views_on_the_error_edge() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
enum class Tree { Leaf(v: Int), Node(tag: Res, left: Box<Tree>, right: Box<Tree>) }
fun sum(t: Tree): Result<Int, String> = when (t) {
    is Tree.Leaf -> if (t.v < 0) Err("bad ${t.v}") else Ok(t.v)
    is Tree.Node -> Ok(t.tag.id + sum(t.left.value)? + sum(t.right.value)?)
}
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok ${r.success}"); is Err -> println("err " + r.error) } }
fun main(): Unit {
    val good = Tree.Node(Res(1), Box(Tree.Leaf(2)), Box(Tree.Node(Res(3), Box(Tree.Leaf(4)), Box(Tree.Leaf(5)))))
    show(sum(good))
    val bad = Tree.Node(Res(6), Box(Tree.Leaf(7)), Box(Tree.Leaf(-8)))
    show(sum(bad))
    println("end")
}
"#,
        b"ok 15\nerr bad -8\nend\ndrop 6\ndrop 3\ndrop 1\n",
    );
}
