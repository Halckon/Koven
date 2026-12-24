//! SPEC-1326：内建环境 `koven.core` 的只读成员。非空与可空 receiver 得到同一套名字，且无需 import。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

/// 任何形态的非空 receiver 都能读取；长度是 UTF-8 字节数，不是字符数。
#[test]
fn string_length_and_is_empty_accept_every_non_null_receiver() {
    assert_both_native_entries(
        r#"class Named(val name: String)
fun make(): String = "a" + "bc"
fun measured(text: String): Int = text.length
fun main(): Unit {
    val text = make()
    println("${text.length} ${text.isEmpty()} ${"".isEmpty()} ${"中文".length}")
    println("${make().length} ${make().isEmpty()} ${measured(text)}")
    val named = Named(make())
    println("${named.name.length} ${named.name.isEmpty()}")
    val items = listOf(make(), "")
    println("${items[0].length} ${items[1].isEmpty()}")
    val maybe: String? = make()
    if (maybe != null && !maybe.isEmpty()) { println("${maybe.length + text.length}") }
    for (index in 0..<text.length) { println("${index}") }
    val length = 9
    println("${text.length} ${length}")
    val show = { -> println("${text.length}") }
    show()
}
"#,
        b"3 false true 6\n3 false 3\n3 false\n3 true\n6\n0\n1\n2\n3 9\n3\n",
    );
}

/// 空区间与反向区间为 0；`LongRange` 的结果是 `Long`。
#[test]
fn range_size_counts_elements_for_every_non_null_receiver() {
    assert_both_native_entries(
        r#"class Window(val range: IntRange)
fun upTo(count: Int): IntRange = 0..<count
fun main(): Unit {
    val range = 0..<3
    val wide: Long = (0L..4L).size
    println("${range.size} ${(3..<3).size} ${(5..2).size} ${upTo(5).size} ${wide}")
    val window = Window(0..2)
    println("${window.range.size} ${window.range?.size ?: -1}")
    println("${(0..2147483646).size}")
}
"#,
        b"3 0 0 5 5\n3 3\n2147483647\n",
    );
}

/// 安全访问不再要求具名 receiver：临时值、字段与元素只求值一次，空值仍短路。
#[test]
fn safe_members_accept_temporary_field_and_element_receivers() {
    assert_both_native_entries(
        r#"import koven.math.absoluteValue
class Named(val name: String, val nick: String?) {
    deinit() { println("drop ${this.name}") }
}
fun make(present: Boolean): String? {
    println("make")
    if (present) { return "a" + "bc" }
    return null
}
fun range(present: Boolean): IntRange? {
    if (present) { return 0..4 }
    return null
}
fun lengths(items: List<String?>): Int = (items[0]?.length ?: 0) + (items[1]?.length ?: 10)
fun main(): Unit {
    println("${make(true)?.length ?: -1}")
    println("${make(false)?.length ?: -1}")
    println("${make(true)?.isEmpty() ?: true} ${make(false)?.isEmpty() ?: true}")
    println("${range(true)?.size ?: -1} ${range(false)?.size ?: -1}")
    val named = Named("n" + "ame", null)
    println("${named.name?.length ?: -1} ${named.nick?.length ?: -1}")
    val items: List<String?> = listOf("x" + "y", null)
    println("${lengths(items)} ${items[0]?.isEmpty() ?: true}")
    val numbers = listOf(-4)
    println("${numbers[0]?.absoluteValue ?: 0}")
}
"#,
        b"make\n3\nmake\n-1\nmake\nmake\nfalse true\n5 -1\n4 -1\n12 false\n4\ndrop name\n",
    );
}

/// 超出结果位宽的区间中止，不回绕成负数。
#[test]
fn oversized_range_size_aborts() {
    let directory = TestDirectory::create();
    let source = directory.join("oversized.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val range = 0..2147483647\n    println(\"${range.size}\")\n}\n",
    )
    .unwrap();
    let result = run([OsStr::new("run"), source.as_os_str()]);
    assert!(!result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("integer overflow in range size"),
        "{stderr}"
    );
}

/// 名字只属于对应 receiver，调用形态不能混用，可空 receiver 仍须判空，用户源码也不能借此声明扩展。
#[test]
fn core_members_keep_their_receiver_and_call_shape() {
    let directory = TestDirectory::create();
    let source = directory.join("negative.ko");
    for (label, text, code) in [
        ("length_is_a_property", "val x = \"a\".length()", "L0119"),
        ("is_empty_is_a_function", "val x = \"a\".isEmpty", "L0080"),
        (
            "is_empty_takes_nothing",
            "val x = \"a\".isEmpty(1)",
            "L0121",
        ),
        ("string_has_no_size", "val x = \"a\".size", "L0080"),
        (
            "int_has_no_length",
            "val n = 3\n    val x = n.length",
            "L0080",
        ),
        (
            "nullable_needs_a_check",
            "val s: String? = \"a\"\n    val x = s.length",
            "L0165",
        ),
    ] {
        fs::write(&source, format!("fun main(): Unit {{\n    {text}\n}}\n")).unwrap();
        let result = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{label}: {stderr}");
        assert!(stderr.contains(code), "{label} expected {code}: {stderr}");
    }
    fs::write(
        &source,
        "val String.width: Int get() = 1\nfun main(): Unit { }\n",
    )
    .unwrap();
    let result = run([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("L0176"), "{stderr}");
}
