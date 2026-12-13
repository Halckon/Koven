//! 移入他型局部（剩余分组 5）：如 `val y: R? = r`，源值整体移出，目标以转换后的新值初始化（前端
//! 之后对 `r` 报 L0131）。内核的 Transfer 要求同类型，投影为源的 Move 加目标的 Init（或替换）。
//! 期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class R(val n: Int)\n\
fun eat(own r: R): Unit {}\n\
fun eatn(own r: R?): Unit {}\n\
fun look(r: R): Unit {}\n\
fun lookn(r: R?): Unit {}\n\
fun keep(r: R): borrow R from r = r\n\
fun <T> eatg(own x: T) {}\n";

/// 内核拒绝时返回码与相对 `fun f` 的偏移；投影报告范围外时返回 Err。
fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind(function).expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn a_retyped_move_consumes_the_source_and_initializes_the_target() {
    for (function, expected) in [
        ("fun f(own r: R) { val y: R? = r }", None),
        ("fun f(own r: R) { val y: R? = (r) }", None),
        ("fun f(own r: R) { val y: R? = r; lookn(y) }", None),
        ("fun f(own r: R) { var y: R? = null; y = r; eatn(y) }", None),
        // 前端 L0131 `r`：源已移出。
        (
            "fun f(own r: R) { val y: R? = r; eat(r) }",
            Some(("MOVE_UNAVAILABLE", 37)),
        ),
        (
            "fun f(own r: R) { val y: R? = r; look(r) }",
            Some(("LOAN_UNAVAILABLE", 38)),
        ),
        (
            "fun f(own r: R) { var y: R? = null; y = r; eat(r) }",
            Some(("MOVE_UNAVAILABLE", 47)),
        ),
        (
            "fun f(own r: R, c: Boolean) { if (c) { eat(r) }; val y: R? = r }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
        // 前端 L0131 `y`：目标是独立的跟踪值。
        (
            "fun f(own r: R) { val y: R? = r; eatn(y); eatn(y) }",
            Some(("MOVE_UNAVAILABLE", 47)),
        ),
        // 泛型来源同理（前端接受；之后再用报 L0131 `x`）。
        ("fun <T> f(own x: T) { var y: T? = null; y = x }", None),
        (
            "fun <T> f(own x: T) { var y: T? = null; y = x; eatg(x) }",
            Some(("MOVE_UNAVAILABLE", 52)),
        ),
        // 前端 L0135 `r`：借用存续期间移出。
        (
            "fun f(own r: R) { borrow val b = keep(r); val y: R? = r; look(b) }",
            Some(("LOAN_CONFLICT", 54)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
