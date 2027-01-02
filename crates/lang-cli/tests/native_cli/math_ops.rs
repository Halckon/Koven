//! STD-FOLLOWUP P4：`koven.math` 的 `clamp` 边界测试。
use super::*;

#[test]
fn math_clamp_int_long_float_double_work_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.math.*

fun main(): Unit {
    println("${clamp(-5, 0, 10)} ${clamp(5, 0, 10)} ${clamp(15, 0, 10)} ${clamp(7, 7, 7)}")
    println("${clamp(-5L, 0L, 10L)} ${clamp(5L, 0L, 10L)} ${clamp(15L, 0L, 10L)} ${clamp(7L, 7L, 7L)}")
    println("${clamp(-1.5f, 0.0f, 1.0f)} ${clamp(0.5f, 0.0f, 1.0f)} ${clamp(2.5f, 0.0f, 1.0f)}")
    println("${clamp(-1.5, 0.0, 1.0)} ${clamp(0.5, 0.0, 1.0)} ${clamp(2.5, 0.0, 1.0)}")
}
"#,
        b"0 5 10 7\n0 5 10 7\n0.0 0.5 1.0\n0.0 0.5 1.0\n",
    );
}
