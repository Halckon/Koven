//! 交付、清理和逐路径核验使用相同的两个入口和资源声明。
pub(super) fn handoff(op: &str) -> String {
    source(&format!("flag {op} take(unrelated)"))
}

pub(super) fn source(expression: &str) -> String {
    include_str!("../../../differential_cases/cleanup-conditional-after-join.ko")
        .replace("if (flag) {\n        consume(original)\n    }", expression)
        + "\nfun take(own item: Resource): Boolean = true\n"
}
