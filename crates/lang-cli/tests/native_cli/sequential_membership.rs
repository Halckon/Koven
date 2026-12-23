//! SPEC-0973（Guide 12 顺序容器包含性，v0.92）：`x in c` / `x !in c` 作用于 Array/List/MutableList/View，
//! 无需 import；先左后右各求值一次，两侧以 Borrow 参与，按 `contains` 合同（IEEE `==`）比较。
use super::assert_both_native_entries;

/// 未 import 任何包：Array/List/MutableList 的命中、未命中与取反；String 元素；`NaN` 不被包含。
#[test]
fn membership_runs_on_every_sequential_container_without_imports() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val l = listOf(1, 2, 3, 2)
    val m = mutableListOf(4, 5)
    val a = arrayOf(7, 8, 9)
    println("${2 in l} ${9 in l} ${2 !in l} ${9 !in l}")
    println("${5 in m} ${6 in m} ${6 !in m}")
    println("${9 in a} ${1 in a} ${1 !in a}")
    val words = listOf("a".clone(), "b".clone())
    println("${"b" in words} ${"c" in words} ${"c" !in words}")
    val d = listOf(1.5, 0.0 / 0.0)
    println("${1.5 in d} ${(0.0 / 0.0) in d} ${(0.0 / 0.0) !in d}")
    val empty = listOf<Int>()
    println("${1 in empty}")
}
"#,
        b"true false false true\ntrue false true\ntrue false true\ntrue false true\ntrue false true\nfalse\n",
    );
}

/// 可空元素满足 Equatable 时，null 与零独立命中；两侧在判定后仍可读。
#[test]
fn nullable_int_list_membership_distinguishes_null_zero_and_absence() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val nullKey: Int? = null
    val zeroKey: Int? = 0
    val missingKey: Int? = 7
    val values = listOf<Int?>(null, 0)
    val withoutNull = listOf<Int?>(0)
    println("${nullKey in values} ${nullKey !in values}")
    println("${zeroKey in values} ${zeroKey !in values}")
    println("${missingKey in values} ${missingKey !in values}")
    println("${nullKey in withoutNull} ${nullKey !in withoutNull}")
    println("${zeroKey in withoutNull} ${zeroKey !in withoutNull}")
    println("${nullKey ?: -1} ${zeroKey ?: -1} ${missingKey ?: -1} ${values.size} ${withoutNull.size}")
}
"#,
        b"true false\ntrue false\nfalse true\nfalse true\ntrue false\n-1 0 7 2 1\n",
    );
}

/// `View` 只检查视图范围内的元素；只为构造视图 import `drop`，`in` 本身不依赖 import。
#[test]
fn view_membership_only_sees_the_view_range() {
    assert_both_native_entries(
        r#"import koven.algorithms.drop

fun window(view: View<Int>): Unit {
    println("${3 in view} ${1 in view} ${1 !in view}")
}

fun main(): Unit {
    val l = listOf(1, 2, 3)
    window(l.drop(1))
}
"#,
        b"true false true\n",
    );
}

/// 左侧整数字面量以元素类型定型；Map 键同规则回归。
#[test]
fn integer_literal_left_operand_takes_the_element_type() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    println("${1 in listOf(1L)} ${1 !in arrayOf(2L)} ${3 in mutableListOf<Byte>()}")
    var keys = mutableMapOf<Long, Int>()
    keys.put(7L, 1)
    println("${7 in keys} ${8 !in keys}")
}
"#,
        b"true true false\ntrue true\n",
    );
}

/// 先左后右各求值一次；与 `c.contains(x)` 的顺序不同。左侧 `return` / `?` 提前退出时右侧不求值。
#[test]
fn left_operand_is_evaluated_first_and_once() {
    assert_both_native_entries(
        r#"
fun pick(tag: String, value: Int): Int {
    println(tag)
    return value
}
fun mk(tag: String): List<Int> {
    println(tag)
    return listOf(1, 2, 3)
}
fun early(stop: Boolean): Boolean {
    return (if (stop) { println("return"); return true } else { pick("l", 2) }) in mk("r")
}
fun check(k: Int): Result<Int, String> = if (k < 0) Err("neg") else Ok(k)
fun propagated(k: Int): Result<Boolean, String> = Ok(check(k)? !in mk("r"))
fun show(r: Result<Boolean, String>): Unit {
    when (r) { is Ok -> println("ok ${r.success}"); is Err -> println("err " + r.error) }
}
fun main(): Unit {
    println("${pick("l", 2) in mk("r")}")
    println("${pick("l", 7) !in mk("r")}")
    println("${early(true)} ${early(false)}")
    show(propagated(-1))
    show(propagated(3))
}
"#,
        b"l\nr\ntrue\nl\nr\ntrue\nreturn\nl\nr\ntrue true\nerr neg\nr\nok false\n",
    );
}

/// 左侧 MoveOnly 临时值以 Borrow 参与并在判定后析构；容器不被消费，判定后仍可用；用户同名 `contains` 不参与。
#[test]
fn operands_are_borrowed_and_user_contains_is_ignored() {
    assert_both_native_entries(
        r#"
fun nm(k: Int): String = "n${k}"
fun contains(source: List<String>, element: String): Boolean = false
fun containsElement(source: List<String>, element: String): Boolean = false

fun main(): Unit {
    val names = listOf(nm(1), nm(2))
    println("${nm(2) in names} ${nm(3) in names}")
    val probe = nm(1)
    println("${probe in names} ${probe !in names}")
    println(probe)
    println("${names.size}")
}
"#,
        b"true false\ntrue false\nn1\n2\n",
    );
}
