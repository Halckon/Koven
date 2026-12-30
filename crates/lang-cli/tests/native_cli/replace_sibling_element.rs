//! 遍历字段容器或 `inout` 容器的一个元素时，原地替换同容器的另一兄弟元素。
use super::assert_both_native_entries;

#[test]
fn field_container_replaces_sibling_element_during_iteration() {
    assert_both_native_entries(
        r#"
class H(val g: MutableList<MutableList<Int>>, var other: Int)

fun main(): Unit {
    val h = H(mutableListOf(mutableListOf(1, 2), mutableListOf(3)), 0)
    for (x in h.g[0]) {
        val len = h.g.size
        h.g[1] = mutableListOf(x, len, 9)
        h.other = x + len
    }
    println("${h.g[0].size},${h.g[1].size},${h.g[1][0]},${h.g[1][1]},${h.other}")
}
"#,
        b"2,3,2,2,4\n",
    );
}

#[test]
fn inout_container_and_nested_field_replace_sibling_element_during_iteration() {
    assert_both_native_entries(
        r#"
class Inner(val g: MutableList<MutableList<Int>>)
class Outer(val inner: Inner)

fun edit_inout(inout g: MutableList<MutableList<Int>>): Unit {
    for (x in g[0]) {
        g[1] = mutableListOf(x, 7, 8)
    }
}

fun main(): Unit {
    val outer = Outer(Inner(mutableListOf(mutableListOf(4, 5), mutableListOf(0))))
    for (x in outer.inner.g[0]) {
        outer.inner.g[1] = mutableListOf(x, 9)
    }
    var lists = mutableListOf(mutableListOf(10, 11), mutableListOf(0))
    edit_inout(&lists)
    println("${outer.inner.g[1].size},${outer.inner.g[1][0]},${lists[1].size},${lists[1][0]}")
}
"#,
        b"2,5,3,11\n",
    );
}
