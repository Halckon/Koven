//! SPEC-0886：`koven.text` 字节级查询与 `parseInt`（Guide 13 v0.62）。
//! 期望按 Kotlin `startsWith`/`endsWith`/`contains` 语义与 UTF-8 字节偏移推导：`中文` 占 6 字节。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn text_queries_use_exact_utf8_bytes_and_parse_int_keeps_parse_long_errors() {
    assert_both_native_entries(
        r#"
import koven.text.ParseError
import koven.text.contains
import koven.text.endsWith
import koven.text.indexOfBytes
import koven.text.parseInt
import koven.text.startsWith

fun show(text: String): Unit {
    val parsed = parseInt(text)
    when (parsed) {
        is Ok -> println("ok ${parsed.success}")
        is Err -> when (parsed.error) {
            is ParseError.InvalidDigit -> println("invalid")
            is ParseError.MissingDigits -> println("missing")
            is ParseError.OutOfRange -> println("range")
        }
    }
}

fun main(): Unit {
    val text = "中文abc中"
    println("${text.startsWith("中文")} ${text.startsWith("文")} ${text.startsWith("")} ${"a".startsWith("ab")}")
    println("${text.endsWith("c中")} ${text.endsWith("")} ${"b".endsWith("ab")}")
    println("${text.indexOfBytes("abc")} ${text.indexOfBytes("中")} ${text.indexOfBytes("x")} ${text.indexOfBytes("")}")
    println("${text.contains("bc中")} ${"ab".contains("abc")} ${"".contains("")}")
    show("-2147483648")
    show("2147483647")
    show("2147483648")
    show("+42")
    show("4x")
    show("-")
}
"#,
        "true false true false\ntrue true false\n6 0 -1 0\ntrue false true\nok -2147483648\nok 2147483647\nrange\nok 42\ninvalid\nmissing\n".as_bytes(),
    );
}

/// 查询与其他 `koven.text` 扩展一样需要显式导入，不进入默认环境。
#[test]
fn queries_require_explicit_import() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val found = \"abc\".startsWith(\"a\")\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}
