use super::assert_both_native_entries;

#[test]
fn nullable_char_safe_code_and_elvis() {
    let source = r#"
fun safeCode(c: Char?): Int = c?.code ?: -1

fun nonNullSafeCode(c: Char): Int = c?.code ?: -1

fun localSafeCode(flag: Boolean): Int {
    val c: Char? = if (flag) 'Z' else null
    return c?.code ?: -1
}

fun main() {
    println("${safeCode('A')}")
    println("${safeCode(null)}")
    println("${nonNullSafeCode('a')}")
    println("${localSafeCode(true)}")
    println("${localSafeCode(false)}")
}
"#;
    assert_both_native_entries(source, b"65\n-1\n97\n90\n-1\n");
}
