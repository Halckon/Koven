//! 值位置的跳转与 Nothing 调用（剩余分组 4）。Guide 06：`return`、`break`、`continue` 是 `Nothing`
//! 类型的跳转表达式，可出现在值位置；Nothing 调用同样没有正常后继。外层调用已求值的 own 实参随
//! 跳转被取走。期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun two(own a: Res, b: Int): Unit {}\n\
fun lk2(a: Res, b: Int): Unit {}\n\
fun stop(): Nothing = stop()\n\
fun stopr(own r: Res): Nothing = stop()\n";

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
fn nothing_calls_in_value_positions_end_the_path() {
    for (function, expected) in [
        ("fun f(own r: Res) { val b = stop() == 1; eat(r) }", None),
        ("fun f(own r: Res) { two(r, stop()) }", None),
        ("fun f(own r: Res) { two(r, stop()); eat(r) }", None),
        ("fun f(own r: Res): Int = stop()", None),
        ("fun f(own r: Res): Int = stopr(r)", None),
        // Elvis 的 null 边以 Nothing 调用结束：汇合只来自非空边（复审）。
        (
            "fun f(own x: Res?) { val y = x ?: error(\"no\"); eat(y) }",
            None,
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: stopr(r); eat(r) }",
            None,
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: stopr(r); eat(y); eat(r); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 76)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn jumps_in_value_positions_take_the_pending_arguments() {
    for (function, expected) in [
        ("fun f(own r: Res) { two(r, return) }", None),
        ("fun f(own r: Res) { lk2(r, return); eat(r) }", None),
        (
            "fun f(own r: Res, c: Boolean) { val u = if (return) 1 else 2; eat(r) }",
            None,
        ),
        // 前端 L0131：`break` 离开时外层调用已求值的 own 实参被取走，循环后再用。
        (
            "fun f(own r: Res): Int { while (true) { two(r, break) }; eat(r); return 1 }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
