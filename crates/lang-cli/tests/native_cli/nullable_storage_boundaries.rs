//! 可空容器、枚举、值类与 Range 的组合边界：前端放行的程序必须能构建，或明确报告未实现。
use super::{TestDirectory, assert_both_native_entries, build};
use std::fs;

/// 程序里只有安全成员用到 `abort`、`Int` 或 `Boolean` 时，它们仍须登记。
#[test]
fn safe_size_declares_its_own_runtime_and_types() {
    for (source, expected) in [
        (
            "fun main(): Unit {\n    val range: IntRange? = 1..3\n    val count = range?.size\n}\n",
            "",
        ),
        (
            "fun main(): Unit {\n    val text: String? = \"a\"\n    val empty = text?.isEmpty()\n    if (empty == true) { println(\"empty\") } else { println(\"text\") }\n}\n",
            "text\n",
        ),
        (
            "fun count(range: LongRange?): Long? = range?.size\nfun main(): Unit {\n    if (count(1L..3L) == 3L) { println(\"three\") }\n}\n",
            "three\n",
        ),
    ] {
        assert_both_native_entries(source, expected.as_bytes());
    }
}

/// 借用形参判空后只借出载荷，调用方仍持有原值，可以再次传入。
#[test]
fn borrowed_nullable_inline_payloads_narrow_without_moving() {
    assert_both_native_entries(
        r#"value class Label(val text: String)
fun mark(label: Label): Int = 1
fun labels(label: Label?): Int {
    if (label != null) { return mark(label) + mark(label) }
    return 0
}
fun size(items: List<String>?): Int {
    if (items == null) { return 0 }
    return items.size + items.size
}
fun mutable(items: MutableList<Int>?): Int {
    if (items != null) { return items.size }
    return -1
}
fun several(items: List<Int>?): Boolean = items != null && items.size > 1
fun main(): Unit {
    val label: Label? = Label("a" + "b")
    println("${labels(label)} ${labels(label)} ${labels(null)}")
    val items: List<String>? = listOf("c" + "d")
    println("${size(items)} ${size(items)} ${size(null)}")
    println("${mutable(null)} ${several(null)}")
}
"#,
        b"2 2 0\n2 2 0\n-1 false\n",
    );
}

#[test]
fn nullable_map_call_result_supports_a_diverging_fallback() {
    assert_both_native_entries(
        r#"fun table(present: Boolean): MutableMap<Int, String>? {
    if (!present) { return null }
    return mutableMapOf(1 to "a" + "b")
}
fun count(present: Boolean): Int {
    val values = table(present) ?: return -1
    return values.size
}
fun main(): Unit { println("${count(false)} ${count(true)}") }
"#,
        b"-1 1\n",
    );
}

/// 元素只在判空与复制期间借出，下标求值一次，列表保持完整。
#[test]
fn nullable_string_element_clones_leave_the_list_intact() {
    assert_both_native_entries(
        r#"fun at(index: Int): Int {
    println("index ${index}")
    return index
}
fun main(): Unit {
    val names: List<String?> = listOf("k" + "k", null)
    println(names[at(0)]?.clone() ?: "none")
    println(names[at(1)]?.clone() ?: "none")
    println("${names.size}")
}
"#,
        b"index 0\nkk\nindex 1\nnone\n2\n",
    );
}

/// 清空或删到零长度后仍可继续追加，析构只释放一次缓冲区。
#[test]
fn emptied_mutable_lists_keep_their_buffer_until_drop() {
    assert_both_native_entries(
        r#"class Item(val label: String) { deinit() { println("drop ${this.label}") } }
fun main(): Unit {
    var items = mutableListOf(Item("a"), Item("b"))
    items.clear()
    println("${items.size}")
    items.add(Item("c"))
    items.removeLast()
    println("${items.size}")
}
"#,
        b"drop b\ndrop a\n0\ndrop c\n0\n",
    );
}

/// 尚未接通的组合要报告未实现，不能以内部错误结束。
#[test]
fn unsupported_combinations_are_reported_as_unsupported() {
    for source in [
        "class Box2(var items: MutableList<Unit>)\nfun main(): Unit {\n    var box = Box2(mutableListOf(println(\"x\")))\n    box.items[0] = println(\"z\")\n}\n",
        "enum class M { A(text: String), B }\nfun same(inout left: M, right: M): Boolean = right == left\nfun main(): Unit {\n    var value = M.A(\"a\" + \"b\")\n    println(\"${same(&value, M.B)}\")\n}\n",
    ] {
        let directory = TestDirectory::create();
        let path = directory.join("main.ko");
        fs::write(&path, source).unwrap();
        let output = build(path.as_os_str(), "main", directory.join("main").as_os_str());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_ne!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(stderr.contains("UnsupportedNode"), "{source}: {stderr}");
    }
}
