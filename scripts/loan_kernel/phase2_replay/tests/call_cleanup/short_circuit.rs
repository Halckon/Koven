//! 交付、清理和逐路径核验使用相同的两个入口和资源声明。
pub(super) fn handoff(op: &str) -> String {
    source(&format!("flag {op} take(unrelated)"))
}

pub(super) fn guarded(op: &str, result: bool) -> String {
    source(&format!(
        "if (flag {op} take(unrelated)) {{ consume(original) }}"
    ))
    .replace("Boolean = true", &format!("Boolean = {result}"))
}

pub(super) fn saved(op: &str, result: bool, explicit: bool) -> String {
    let binding = if explicit {
        "chosen: Boolean"
    } else {
        "chosen"
    };
    source(&format!(
        "val {binding} = flag {op} take(unrelated)\n    if (chosen) {{ consume(original) }}"
    ))
    .replace("Boolean = true", &format!("Boolean = {result}"))
}

/// 用完全相同的断言核对直接条件、推断类型和显式 Boolean 三种写法。
pub(super) fn with_guards(
    op: &str,
    result: bool,
    inspect: impl Fn(&crate::call_graph::Unit<'_>) -> Result<(), String>,
) -> Result<(), String> {
    for text in [
        guarded(op, result),
        saved(op, result, false),
        saved(op, result, true),
    ] {
        crate::call_graph::with_source(&text, &inspect)?;
    }
    Ok(())
}

/// 源码、右侧求值与跳过的块、实际交付的资源槽。绑定布尔结果不增加资源槽。
pub(super) fn cases() -> impl Iterator<Item = (String, [usize; 2], usize)> {
    [("&&", [1, 2]), ("||", [2, 1])]
        .into_iter()
        .flat_map(|(op, arms)| {
            [
                (handoff(op), arms, 1),
                (
                    source(&format!("val result = flag {op} take(unrelated)")),
                    arms,
                    1,
                ),
                (
                    source(&format!("val chosen: Boolean = flag {op} take(original)")),
                    arms,
                    0,
                ),
            ]
        })
}

pub(super) fn source(expression: &str) -> String {
    include_str!("../../../differential_cases/cleanup-conditional-after-join.ko")
        .replace("if (flag) {\n        consume(original)\n    }", expression)
        + "\nfun take(own item: Resource): Boolean = true\n"
}
