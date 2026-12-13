//! 控制表达式与 Elvis 臂内的 `?` 传播（剩余分组 4）。Err 出口与 `return` 相同：外层调用已求值的操作数
//! 作为部分调用交给内核（`abandon_pending`），其余路径照常汇合。期望值经带标准源码的前端核对。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project_with_standard;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun eat(own r: Res): Unit {}\n\
fun two(own a: Res, b: Int): Unit {}\n\
fun lk2(a: Res, b: Int): Unit {}\n\
fun ri(): Result<Int, String> = Ok(1)\n\
fun rr(own r: Res): Result<Int, String> = Ok(1)\n";

/// 内核拒绝时返回码与相对 `fun f` 的偏移；投影报告范围外时返回 Err。
fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project_with_standard(&source, "case.ko", "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn propagation_inside_arms_is_an_exit_of_the_arm() {
    for (function, expected) in [
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { val x = if (c) ri()? else 1; eat(r); return Ok(x) }",
            None,
        ),
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { val x = if (c) rr(r)? else 1; eat(r); return Ok(x) }",
            Some(("MOVE_UNAVAILABLE", 87)),
        ),
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { lk2(r, if (c) ri()? else 1); eat(r); return Ok(1) }",
            None,
        ),
        // 前端 L0131：Err 出口之前，外层调用已求值的 Borrow 实参照常检查。
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { eat(r); lk2(r, if (c) ri()? else 1); return Ok(1) }",
            Some(("LOAN_UNAVAILABLE", 65)),
        ),
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { two(r, if (c) ri()? else 1); return Ok(1) }",
            None,
        ),
        (
            "fun f(own r: Res, c: Boolean): Result<Int, String> { val x = when { c -> ri()?; else -> 2 }; eat(r); eat(r); return Ok(x) }",
            Some(("MOVE_UNAVAILABLE", 105)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
