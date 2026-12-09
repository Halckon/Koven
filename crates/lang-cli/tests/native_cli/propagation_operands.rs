//! SPEC-0909：`?` 失败边结束外层调用的待定实参借用与活动视图（V1 验收程序 expr_eval）。
//! 失败边与 `return` 一样结束它们；成功边继续持有，所以每个 owner 在所有路径上恰好析构一次。
use super::assert_both_native_entries;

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
