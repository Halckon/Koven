//! SPEC-0906：`koven.text` 的 `trim`/`trimStart`/`trimEnd`（Guide 13 v0.67）。
//! 空白集合按 Kotlin `Char.isWhitespace` 推导（JVM 上即 `Character.isWhitespace || isSpaceChar`）：
//! U+0009–000D、U+001C–0020、U+00A0、U+1680、U+2000–200A、U+2028、U+2029、U+202F、U+205F、U+3000。
//! U+0085 与 U+200B 不属于该集合，必须原样保留；结果是复制出的新 String，源仍有效。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn trim_removes_kotlin_whitespace_scalars_and_keeps_source() {
    assert_both_native_entries(
        r#"
import koven.text.byteLength
import koven.text.trim
import koven.text.trimEnd
import koven.text.trimStart

fun ch(code: Int): String = "${Char(code)}"

fun show(text: String): Unit {
    println("[${text.trim()}][${text.trimStart()}][${text.trimEnd()}]")
}

fun main(): Unit {
    show("\t\n a b \r ")
    show(ch(12288) + ch(160) + "中 文" + ch(8232) + ch(8287))
    show(ch(28) + "x" + ch(133))
    show(ch(8199) + "y" + ch(8203))
    show(ch(8208) + "z" + ch(8240))
    show(" " + ch(12288) + ch(5760) + ch(8233) + " ")
    show("")
    val source = "  k  "
    val trimmed = source.trim()
    println("${source.byteLength()}|${trimmed}|${source}")
}
"#,
        concat!(
            "[a b][a b \r ][\t\n a b]\n",
            "[中 文][中 文\u{2028}\u{205f}][\u{3000}\u{a0}中 文]\n",
            "[x\u{85}][x\u{85}][\u{1c}x\u{85}]\n",
            "[y\u{200b}][y\u{200b}][\u{2007}y\u{200b}]\n",
            "[\u{2010}z\u{2030}][\u{2010}z\u{2030}][\u{2010}z\u{2030}]\n",
            "[][][]\n",
            "[][][]\n",
            "5|k|  k  \n",
        )
        .as_bytes(),
    );
}

/// 与其他 `koven.text` 扩展一样需要显式导入，不进入默认环境。
#[test]
fn trim_requires_explicit_import() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val trimmed = \" a \".trim()\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}
