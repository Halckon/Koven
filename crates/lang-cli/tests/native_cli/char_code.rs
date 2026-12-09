//! SPEC-0883：Char 码点（Guide 04 v0.60）。`c.code` 总成功；`Char(code)` 对代理区与越界码点 Abort，
//! `code.toCharOrNull()` 交付 null。期望文本由 OpenJDK 25 的 `Character.isValidCodePoint` 与代理区判定生成。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn char_code_points_round_trip_and_reject_surrogates_and_out_of_range_values() {
    assert_both_native_entries(
        r#"
fun show(label: String, value: Char?): Unit {
    if (value == null) { println("${label}=null") } else { println("${label}=${value} ${value.code}") }
}

fun main(): Unit {
    val letter = 'A'
    println("${letter.code} ${'中'.code} ${Char(66)} ${Char(0x1F600).code}")
    show("min", 0.toCharOrNull())
    show("max", 1114111.toCharOrNull())
    show("above", 1114112.toCharOrNull())
    show("negative", (-1).toCharOrNull())
    show("lowSurrogate", 56320.toCharOrNull())
    show("highSurrogate", 55296.toCharOrNull())
    show("beforeSurrogate", 55295.toCharOrNull())
    show("afterSurrogate", 57344.toCharOrNull())
}
"#,
        "65 20013 B 128512\nmin=\u{0} 0\nmax=\u{10FFFF} 1114111\nabove=null\nnegative=null\nlowSurrogate=null\nhighSurrogate=null\nbeforeSurrogate=\u{D7FF} 55295\nafterSurrogate=\u{E000} 57344\n".as_bytes(),
    );
}

#[test]
fn char_constructor_of_a_surrogate_aborts_with_the_checked_conversion_message() {
    let directory = TestDirectory::create();
    let source = directory.join("surrogate.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val code = 55296\n    println(\"${Char(code)}\")\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(134), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("value out of range for Char"), "{stderr}");
}
