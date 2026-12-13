//! 控制表达式作 `for` 来源（剩余分组 4）。Guide 12：temporary source 由隐藏 owner 承接，没有别名，
//! 只需求值。各臂交出新值（调用、字面量、跳转）时，与调用来源相同处理；臂中触及移动专属跟踪值的
//! 形状，前端把来源当作在回边上重新求值（例如 `if (c) { eatl(l); mkl() } ..` 在臂内报 L0131），与
//! 只求值一次的 Guide 不符，报告范围外。期望值经带标准源码的前端核对。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project_with_standard;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun eatl(own l: List<Res>): Unit {}\n\
fun mkl(): List<Res> = listOf(Res(1))\n";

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
fn control_sources_with_fresh_arms_are_temporaries() {
    for (function, expected) in [
        (
            "fun f(own l: List<Res>, c: Boolean) { for (x in if (c) mkl() else mkl()) { look(x) }; eatl(l) }",
            None,
        ),
        (
            "fun f(own l: List<Res>, c: Boolean) { for (x in if (c) { return } else mkl()) { look(x) }; eatl(l) }",
            None,
        ),
        // 前端 L0131：循环体在上一轮已移出 `r`。
        (
            "fun f(own r: Res, c: Boolean) { for (x in if (c) mkl() else mkl()) { eat(r) } }",
            Some(("MOVE_UNAVAILABLE", 73)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn control_sources_touching_tracked_values_stay_out_of_scope() {
    for function in [
        "fun f(own l: List<Res>, own m: List<Res>, c: Boolean) { for (x in if (c) l else m) { look(x) }; eatl(l) }",
        "fun f(own l: List<Res>, c: Boolean) { for (x in if (c) { eatl(l); mkl() } else mkl()) { look(x) }; eatl(l) }",
        "fun f(own l: List<Res>, c: Boolean) { for (x in when { c -> l; else -> mkl() }) { look(x) }; eatl(l) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
