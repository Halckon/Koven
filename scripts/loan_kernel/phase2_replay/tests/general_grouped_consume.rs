//! 带括号的 `consume()` receiver（剩余分组 5）。Guide 10：group 透明继承内部类别，`(m).consume()`
//! 与 `m.consume()` 相同地整体移交 owned 本地根（Guide 12）；前端把之后的诊断标在内部名称上。
//! 期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "fun count(m: Map<String, Int>): Unit {}\n";

/// 内核拒绝时返回码与相对 `fun f` 的偏移；投影报告范围外时返回 Err。
fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn a_grouped_receiver_is_consumed_like_the_name() {
    for (function, expected) in [
        (
            "fun f() { var m = mutableMapOf<String, Int>(); val r = (m).consume() }",
            None,
        ),
        // 前端 L0131 `m`：移交之后读取、再次移交、条件移交之后读取。
        (
            "fun f() { var m = mutableMapOf<String, Int>(); val r = ((m)).consume(); val n = m.size }",
            Some(("LOAN_UNAVAILABLE", 80)),
        ),
        (
            "fun f() { var m = mutableMapOf<String, Int>(); val r = (m).consume(); count(r); val k = (m).consume() }",
            Some(("MOVE_UNAVAILABLE", 89)),
        ),
        (
            "fun f(c: Boolean) { var m = mutableMapOf<String, Int>(); if (c) { val r = (m).consume() }; val n = m.size }",
            Some(("LOAN_UNAVAILABLE", 99)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
