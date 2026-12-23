//! SPEC-1320 (L1)：`T?` 与 `T` 的名义值直接 `==` / `!=`，操作数各求值一次。
use super::assert_both_native_entries;

#[test]
fn mixed_nullable_nominal_equality_compares_presence_then_value() {
    assert_both_native_entries(
        r#"value class Point(val x: Int, val y: Int)
enum class Shape { Empty, Dot(size: Int) }

fun point(tag: String, x: Int): Point {
    println(tag)
    return Point(x, 0)
}
fun maybe(tag: String, present: Boolean): Point? {
    println(tag)
    if (present) { return Point(1, 0) }
    return null
}
fun isEmpty(shape: Shape?): Boolean = shape == Shape.Empty

fun main(): Unit {
    println("${point("left", 1) == maybe("right", true)}")
    println("${maybe("left", true) != point("right", 2)}")
    println("${maybe("left", false) == point("right", 0)}")
    println("${isEmpty(Shape.Empty)} ${isEmpty(Shape.Dot(1))} ${isEmpty(null)}")
    println("${Shape.Dot(2) != null} ${isEmpty(Shape.Empty) == true}")
}
"#,
        b"left\nright\ntrue\nleft\nright\ntrue\nleft\nright\nfalse\ntrue false false\ntrue true\n",
    );
}
