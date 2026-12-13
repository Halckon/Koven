//! 带实参的整数运算（剩余分组 2，intrinsic）：checked 运算（`a.checkedMinus(b)`）的另一操作数是
//! 实参，`Char(code)` 的被转换值是语法实参。Guide 04：整数操作数都按值复制。期望值逐例经前端
//! （`analyze_basic_unit_ownership`）核对。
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
fun eat(own r: Res): Unit {}\n";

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
fn integer_operands_are_copied_reads() {
    for (function, expected) in [
        (
            "fun f(own r: Res, x: Int) { val y = 0.checkedMinus(x); val c = Char(x); eat(r) }",
            None,
        ),
        (
            "fun f(own r: Res) { val y = r.n.checkedPlus(r.n); eat(r) }",
            None,
        ),
        // 前端 L0131：读取已移出的根（字段读取标在字段名上）。
        (
            "fun f(own r: Res) { eat(r); val y = 0.checkedMinus(r.n) }",
            Some(("MOVE_UNAVAILABLE", 53)),
        ),
        (
            "fun f(own r: Res) { eat(r); val y = r.n.checkedMinus(1) }",
            Some(("MOVE_UNAVAILABLE", 38)),
        ),
        (
            "fun f(own r: Res) { eat(r); val c = Char(r.n) }",
            Some(("MOVE_UNAVAILABLE", 43)),
        ),
        (
            "fun f(own r: Res) { val c = Char(r.n); eat(r); look(r) }",
            Some(("LOAN_UNAVAILABLE", 52)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
