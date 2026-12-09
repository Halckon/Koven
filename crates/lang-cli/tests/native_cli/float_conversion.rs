//! SPEC-0882：浮点↔整数显式转换（Guide 04 v0.59）。浮点→整数向零截断，NaN/无穷/越界沿 checked
//! 转换 Abort 或由 OrNull 交付 null；整数/浮点→浮点按 IEEE 754 就近偶数舍入。期望文本由 OpenJDK 25
//! 的 `(int)`/`(long)` 截断、`Math.floor/ceil` 判界与 `Double.toString` 生成。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn float_to_integer_truncates_toward_zero_and_or_null_rejects_unrepresentable_values() {
    assert_both_native_entries(
        r#"
fun showI(label: String, value: Int?): Unit {
    if (value == null) { println("${label}=null") } else { println("${label}=${value}") }
}

fun showL(label: String, value: Long?): Unit {
    if (value == null) { println("${label}=null") } else { println("${label}=${value}") }
}

fun showUI(label: String, value: UInt?): Unit {
    if (value == null) { println("${label}=null") } else { println("${label}=${value}") }
}

fun showUL(label: String, value: ULong?): Unit {
    if (value == null) { println("${label}=null") } else { println("${label}=${value}") }
}

fun main(): Unit {
    val nan = 0.0 / 0.0
    val inf = 1.0 / 0.0
    println("${2.9.toInt()} ${(-2.9).toInt()} ${3.7f.toInt()} ${(-0.5).toInt()}")
    println("${(-9223372036854775808.0).toLong()} ${4294967295.9.toUInt()} ${(-0.5).toUInt()}")
    showI("big", 10000000000.0.toIntOrNull())
    showI("nan", nan.toIntOrNull())
    showL("inf", inf.toLongOrNull())
    showL("twoPow63", 9223372036854775807.0.toLongOrNull())
    showI("intMax", 2147483647.9.toIntOrNull())
    showUI("negativeU", (-1.5).toUIntOrNull())
    showUL("twoPow64", 18446744073709551615.0.toULongOrNull())
    showUL("floatU", 3.5f.toULongOrNull())
}
"#,
        b"2 -2 3 0\n-9223372036854775808 4294967295 0\nbig=null\nnan=null\ninf=null\ntwoPow63=null\nintMax=2147483647\nnegativeU=null\ntwoPow64=null\nfloatU=3\n",
    );
}

#[test]
fn integer_and_float_widths_convert_to_float_by_nearest_even_rounding() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val byte: Byte = -128
    println("${16777217.toFloat()} ${9223372036854775807L.toDouble()} ${18446744073709551615uL.toDouble()}")
    println("${0.1f.toDouble()} ${0.1.toFloat()} ${byte.toFloat()} ${255u.toDouble()} ${2.5.toDouble()}")
}
"#,
        b"1.6777216E7 9.223372036854776E18 1.8446744073709552E19\n0.10000000149011612 0.1 -128.0 255.0 2.5\n",
    );
}

#[test]
fn float_to_integer_of_nan_aborts_with_the_checked_conversion_message() {
    let directory = TestDirectory::create();
    let source = directory.join("nan.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val nan = 0.0 / 0.0\n    println(\"${nan.toInt()}\")\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(134), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("value out of range for Int"), "{stderr}");
}
