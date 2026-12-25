//! SPEC-0885：二元运算中整数字面量随对侧已定型整数定型（Guide 03 v0.61）。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn integer_literals_adopt_the_other_operand_type_symmetrically() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val big: Long = 5000000000L
    val small: Short = 7
    val octet: UByte = 250u
    val sum: Long = big + 1
    val product: Long = 3 * big
    val rest: Short = small % 4
    val wrapped: UByte = octet - 1u
    println("${sum} ${product} ${rest} ${wrapped}")
    println("${big == 5000000000} ${small < 8} ${-1 + big} ${100 != small} ${1u + octet}")
}
"#,
        b"5000000001 15000000000 3 249\ntrue true 4999999999 true 251\n",
    );
}

/// 值域不足报 L0090；跨族（无后缀对 UInt）与浮点仍为 L0085，不引入混合算术。
#[test]
fn literal_typing_keeps_range_family_and_float_boundaries() {
    for (body, code) in [
        ("val b: Byte = 1\n    val c = b + 300", "L0090"),
        ("val u: UInt = 1u\n    val v = u + 1", "L0085"),
        ("val d = 1.5\n    val e = d + 1", "L0085"),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, format!("fun main(): Unit {{\n    {body}\n}}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{body}: {stderr}"
        );
    }
}

/// 有主体 when 的普通条件按 `subject == condition` 比较，整数字面量同样随主体定型（Guide 03、06）。
#[test]
fn when_conditions_adopt_the_integer_subject_type() {
    assert_both_native_entries(
        r#"
fun octet(value: Byte): Int = when (value) { -128 -> 1; (7) -> 2; (-8) -> 3; else -> 0 }
fun small(value: Short): Int = when (value) { 1, 2 -> 1; 32767 -> 2; else -> 0 }
fun word(value: Int): Int = when (value) { 1 -> 1; else -> 0 }
fun big(value: Long): Int = when (value) { 1 -> 1; 5000000000 -> 2; else -> 0 }
fun uoctet(value: UByte): Int = when (value) { 0u -> 1; 255u -> 2; else -> 0 }
fun usmall(value: UShort): Int = when (value) { 65535u -> 1; else -> 0 }
fun uword(value: UInt): Int = when (value) { 4294967295u -> 1; else -> 0 }
fun ubig(value: ULong): Int = when (value) { 1u -> 1; else -> 0 }
fun main(): Unit {
    val low: Byte = -128
    println("${octet(low)}${octet(7)}${octet(-8)}${octet(1)}")
    println("${small(2)}${small(32767)}${small(3)} ${word(1)}${word(2)}")
    println("${big(1)}${big(5000000000)}${big(2)}")
    println("${uoctet(0u)}${uoctet(255u)}${uoctet(3u)} ${usmall(65535u)}${uword(4294967295u)}${ubig(1u)}${ubig(2u)}")
}
"#,
        b"1230\n120 10\n120\n120 1110\n",
    );
}

/// 越界报 L0090，跨族与两侧均为字面量时不适配；每个错误条件只报一次。
#[test]
fn when_literal_conditions_keep_range_and_family_boundaries() {
    for (body, code) in [
        (
            "val b: Byte = 1\n    val r = when (b) { 300 -> 1; else -> 0 }",
            "L0090",
        ),
        (
            "val b: Byte = 1\n    val r = when (b) { -129 -> 1; else -> 0 }",
            "L0090",
        ),
        (
            "val b: UByte = 1u\n    val r = when (b) { 1 -> 1; else -> 0 }",
            "L0107",
        ),
        (
            "val b: Byte = 1\n    val r = when (b) { 1L -> 1; else -> 0 }",
            "L0107",
        ),
        (
            "val d = 1.5\n    val r = when (d) { 1 -> 1; else -> 0 }",
            "L0107",
        ),
        ("val r = when (5) { 3000000000 -> 1; else -> 0 }", "L0107"),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, format!("fun main(): Unit {{\n    {body}\n}}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(stderr.matches("error[").count(), 1, "{body}: {stderr}");
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{body}: {stderr}"
        );
    }
}
