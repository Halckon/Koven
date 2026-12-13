//! 通用投影：类型待定（`Copyability::Unknown`）的局部（类型与事实接入）。前端对类型待最终类型选择的
//! 值只在交付（绑定、实参、捕获）时报内部错误，单纯绑定与成员读取不检查；宿主对这类局部不建槽，
//! 函数中其余跟踪值照常判定。触及跟踪值的待定调用（如 `a to 2`）语义待最终类型，报告范围外。期望值
//! 与同一单元上的前端逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project, project_with_standard};
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n";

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
fn locals_of_a_deferred_type_are_not_tracked() {
    for (function, expected) in [
        // 前端 L0131。
        (
            "fun f() { val p = 1 to 2; val r = Res(1); eat(r); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
        (
            "fun f() { val p = 1 to 2; if (p.first == 1) { val r = Res(1); eat(r); look(r) } }",
            Some(("LOAN_UNAVAILABLE", 75)),
        ),
        ("fun f() { val p = 1 to 2; val r = Res(1); eat(r) }", None),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn deferred_calls_touching_tracked_values_stay_out_of_scope() {
    // 前端不把待定调用的实参当作移动（接受其后的 `eat(a)`），语义待最终类型。
    let function = "fun f() { val a = Res(1); val p = a to 2; eat(a) }";
    assert!(projected(function).is_err(), "{function}");
}

#[test]
fn bodyless_functions_have_no_ownership_effects() {
    // 只有声明的函数没有可检查的体（前端接受）：形参建槽后直接返回。
    for function in [
        "fun f(own r: Res)",
        "fun f(own r: Res): Int",
        "fun f(r: Res, own q: Res): Res",
    ] {
        assert_eq!(projected(function), Ok(None), "{function}");
    }
}

#[test]
fn bodyless_borrowed_results_stay_out_of_scope() {
    // 借用返回签名没有体证明来源（前端 L0164），报告范围外（复审）。
    let function = "fun f(h: Res): borrow Res from h";
    assert!(projected(function).is_err(), "{function}");
}

#[test]
fn resolved_pairs_stay_out_of_scope() {
    // 带标准源码时 `to` 的结果是已解析的 `Pair`，前端把操作数移入（L0131/L0133），宿主未建模，
    // 不论结果类型是否待定都报告范围外（复审）。
    for function in [
        "fun f() { val a = Res(1); val p = a to 1; look(a) }",
        "fun f(a: Res) { val p = a to 1 }",
    ] {
        let source = format!("{PRE}{function}\n");
        assert!(
            project_with_standard(&source, "case.ko", "f").is_err(),
            "{function}"
        );
    }
}
