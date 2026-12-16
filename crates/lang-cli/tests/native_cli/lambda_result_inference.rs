//! SPEC-0967（Guide v0.89）：带参 lambda 的结果补解类型实参后，单态实例在 native 上运行。
use super::*;

/// receiver/非 lambda 实参先定参数类型，lambda 结果补出 `R`/`S`；`return value` 与尾值 join。
#[test]
fn parameterized_lambda_results_infer_type_arguments_natively() {
    assert_both_native_entries(
        r#"
fun <T, R> via(own input: T, transform: (T) -> R): R = transform(input)
fun <T, R, S> chain(own input: T, first: (T) -> R, second: (R) -> S): S = second(first(input))

fun main(): Unit {
    val doubled = via(21) { it * 2 }
    println("${doubled}")
    val words = chain(4, { n -> n.toLong() * 10L }, { w -> "w${w}" })
    println(words)
    val sign = via(-3) { n ->
        if (n < 0) {
            return "neg".clone()
        }
        "pos".clone()
    }
    println(sign)
}
"#,
        b"42\nw40\nneg\n",
    );
}
