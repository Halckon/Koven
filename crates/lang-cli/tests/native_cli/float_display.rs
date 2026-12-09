//! SPEC-0877：Float/Double 的 Display 文本与 Kotlin/JVM 一致。
//! 期望输出由 OpenJDK 25.0.5 的 `Double.toString`/`Float.toString` 生成；每行依次是
//! 字符串插值、显式 `toString()` 与 `Display` 上界泛型调用，三者必须同文。
use super::assert_both_native_entries;

#[test]
fn float_and_double_display_match_the_jvm_text_on_every_display_route() {
    assert_both_native_entries(
        include_str!("../fixtures/float-display-0877/cases.ko"),
        include_bytes!("../fixtures/float-display-0877/cases.stdout"),
    );
}
