//! 未选定目标的调用（剩余分组 2）：不带标准源码的单元里 `x.toString()`、`println(..)` 没有选定的
//! 目标，前端照常读取其 receiver 与实参。只有 Copyable 的操作数按读取投影，移动专属的操作数
//! 语义待最终目标，报告范围外。期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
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
fn copyable_operands_of_unselected_calls_are_reads() {
    for (function, expected) in [
        (
            "fun f(own r: Res) { println(r.n.toString()); eat(r) }",
            None,
        ),
        (
            "fun f(x: Int, own r: Res) { val s = x.toString(); eat(r) }",
            None,
        ),
        // 前端 L0131：读取已移出根的字段，标在字段名上。
        (
            "fun f(own r: Res) { eat(r); println(r.n.toString()) }",
            Some(("LOAN_UNAVAILABLE", 38)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn move_only_operands_of_unselected_calls_stay_out_of_scope() {
    // 移动专属 receiver 的未选定成员调用：语义待最终目标。
    let function = "fun f(own r: Res) { r.bogus(); eat(r) }";
    assert!(projected(function).is_err(), "{function}");
}
