//! SPEC-1321 (L20)：`Unit` 元素的追加、插入与替换，保留下标与右侧的求值顺序。
use super::assert_both_native_entries;

const UNIT_LIST: &str = r#"fun mark(tag: String): Unit { println(tag) }
fun at(index: Int): Int {
    println("index ${index}")
    return index
}
"#;

#[test]
fn unit_elements_evaluate_the_value_and_update_the_length() {
    assert_both_native_entries(
        &format!(
            r#"{UNIT_LIST}fun main(): Unit {{
    var values = mutableListOf(mark("first"))
    values.add(mark("added"))
    values.insertAt(at(0), mark("inserted"))
    values[at(1)] = mark("replaced")
    println("${{values.size}}")
    var fixed = arrayOf(mark("array"))
    fixed[0] = mark("array replaced")
    println("${{fixed.size}}")
}}
"#
        ),
        b"first\nadded\nindex 0\ninserted\nindex 1\nreplaced\n3\narray\narray replaced\n1\n",
    );
}
