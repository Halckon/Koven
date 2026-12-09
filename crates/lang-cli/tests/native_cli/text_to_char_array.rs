//! SPEC-0907：`koven.text` 的 `toCharArray`（Guide 13 v0.68）。
//! Koven 的 `Char` 是 Unicode scalar（不是 Kotlin 的 UTF-16 单元），因此一个四字节 UTF-8 字符只产生一个元素。
//! 结果是独立复制的 `Array<Char>`：改写元素不影响源 String。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn to_char_array_decodes_each_utf8_scalar_into_an_independent_copy() {
    assert_both_native_entries(
        r#"
import koven.text.toCharArray

fun main(): Unit {
    val chars = "a中😀\té".toCharArray()
    println("${chars.size}")
    for (c in chars) { println("${c.code} ${c}") }
    println("${"".toCharArray().size}")
    val source = "xy"
    val copied = source.toCharArray()
    copied[0] = 'z'
    println("${source} ${copied[0]}${copied[1]}")
}
"#,
        "5\n97 a\n20013 中\n128512 😀\n9 \t\n233 é\n0\nxy zy\n".as_bytes(),
    );
}

/// 与其他 `koven.text` 扩展一样需要显式导入，不进入默认环境。
#[test]
fn to_char_array_requires_explicit_import() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val chars = \"ab\".toCharArray()\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}
