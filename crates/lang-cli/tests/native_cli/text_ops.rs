//! STD-FOLLOWUP P2：`koven.text` 的 `StringBuilder` 便捷方法与 `parseInt` 边界回归。
use super::*;

#[test]
fn text_string_builder_lines_boolean_and_emptiness_work_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.text.buildString
import koven.text.byteLength

fun main(): Unit {
    val built = buildString({ sb ->
        println("${sb.isEmpty()} ${sb.isNotEmpty()} ${sb.byteLength()}")
        sb.append(true)
        sb.append(":")
        sb.append(false)
        sb.appendLine()
        sb.appendLine("λ\0🌱")
        println("${sb.isEmpty()} ${sb.isNotEmpty()} ${sb.byteLength()}")
        val snapshot = sb.toString()
        println(snapshot)
        sb.clear()
        println("${sb.isEmpty()} ${sb.isNotEmpty()} ${sb.byteLength()}")
        sb.appendLine("ok")
    })
    println(built)
}
"#,
        b"true false 0\nfalse true 19\ntrue:false\n\xce\xbb\0\xf0\x9f\x8c\xb1\n\ntrue false 0\nok\n\n",
    );
}

#[test]
fn text_parse_int_handles_bounds_signs_and_errors_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.text.ParseError
import koven.text.parseInt

fun expectInt(text: String, expected: Int): Unit {
    val r = parseInt(text)
    when (r) {
        is Ok -> if (r.success != expected) { error("wrong int value") }
        is Err -> error("expected int ok")
    }
}

fun expectErr(text: String, code: Int): Unit {
    val r = parseInt(text)
    when (r) {
        is Ok -> error("expected int err")
        is Err -> {
            val problem = r.error
            when (problem) {
                is ParseError.InvalidDigit -> if (problem.offset != code) { error("wrong offset") }
                ParseError.MissingDigits -> if (code != -1) { error("wrong missing") }
                ParseError.OutOfRange -> if (code != -2) { error("wrong range") }
            }
        }
    }
}

fun main(): Unit {
    expectInt("0", 0)
    expectInt("+007", 7)
    expectInt("-0", 0)
    expectInt("2147483647", 2147483647)
    expectInt("-2147483648", -2147483648)
    expectErr("", -1)
    expectErr("+", -1)
    expectErr("-", -1)
    expectErr(" 1", 0)
    expectErr("1 ", 1)
    expectErr("+-1", 1)
    expectErr("2147483648", -2)
    expectErr("-2147483649", -2)
    expectErr("99999999999999999999", -2)
    println("parseInt ok")
}
"#,
        b"parseInt ok\n",
    );
}

#[test]
fn text_parse_long_handles_bounds_signs_and_errors_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.text.ParseError
import koven.text.parseLong

fun expectLong(text: String, expected: Long): Unit {
    val r = parseLong(text)
    when (r) {
        is Ok -> if (r.success != expected) { error("wrong long value") }
        is Err -> error("expected long ok")
    }
}

fun expectLongErr(text: String, code: Int): Unit {
    val r = parseLong(text)
    when (r) {
        is Ok -> error("expected long err")
        is Err -> {
            val problem = r.error
            when (problem) {
                is ParseError.InvalidDigit -> if (problem.offset != code) { error("wrong offset") }
                ParseError.MissingDigits -> if (code != -1) { error("wrong missing") }
                ParseError.OutOfRange -> if (code != -2) { error("wrong range") }
            }
        }
    }
}

fun main(): Unit {
    expectLong("0", 0L)
    expectLong("+007", 7L)
    expectLong("-0", 0L)
    expectLong("9223372036854775807", 9223372036854775807L)
    expectLong("-9223372036854775808", -9223372036854775807L - 1L)
    expectLongErr("", -1)
    expectLongErr("+", -1)
    expectLongErr("-", -1)
    expectLongErr(" 1", 0)
    expectLongErr("1 ", 1)
    expectLongErr("+-1", 1)
    expectLongErr("9223372036854775808", -2)
    expectLongErr("-9223372036854775809", -2)
    println("parseLong ok")
}
"#,
        b"parseLong ok\n",
    );
}
