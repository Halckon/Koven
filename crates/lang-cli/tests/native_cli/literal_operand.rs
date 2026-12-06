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
