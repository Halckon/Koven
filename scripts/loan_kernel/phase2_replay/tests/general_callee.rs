//! 通用投影：以名称调用函数值，以及宿主不得交给内核的非法移交。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断（码、主区间文本）；偏移从被测函数的
//! `fun` 起算，None 为双方接受。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const PRE: &str = "class R(val id: Int)\n\
fun take(own r: R) {}\n\
fun runo(own g: () -> Unit) {}\n\
fun <T> runo2(own g: (T) -> Unit) {}\n\
fun <T> eat(own x: T) {}\n\
fun <T> mkid(own x: T): T = x\n";

/// 首个拒绝的码与相对被测函数的偏移；范围外时 panic。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("\nfun ").expect("测试函数") + 1;
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn calling_a_tracked_function_value_by_name_reads_it() {
    // `g()` 读取 g；若投影跳过名称 callee，移出后的调用会被静默接受（Inout 与泛型切片复审发现，
    // 主干已有）。
    for (function, expected) in [
        ("fun f(own g: () -> Unit) { g(); runo(g) }", None),
        ("fun f(own g: () -> Unit) { g(); g() }", None),
        // L0131 "g" @36
        (
            "fun f(own g: () -> Unit) { runo(g); g() }",
            Some(("LOAN_UNAVAILABLE", 36)),
        ),
        // L0131 "g" @38
        (
            "fun f(own g: () -> Unit) { val h = g; g() }",
            Some(("LOAN_UNAVAILABLE", 38)),
        ),
        // L0131 "g" @59
        (
            "fun f(own g: () -> Unit, c: Boolean) { if (c) { runo(g) }; g() }",
            Some(("LOAN_UNAVAILABLE", 59)),
        ),
        // L0131 "g" @48
        (
            "fun f(own g: () -> Unit) { runo(g); if (true) { g() } }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        // L0131 "g" @32
        (
            "fun f() { val g = { }; runo(g); g() }",
            Some(("LOAN_UNAVAILABLE", 32)),
        ),
        // L0131 "g" @52
        (
            "fun <T> f(own g: (T) -> Unit, own x: T) { runo2(g); g(x) }",
            Some(("LOAN_UNAVAILABLE", 52)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn moves_the_kernel_cannot_express_stay_out_of_scope() {
    // 内核的移交要求同类型、替换要求可变局部；投影若照常发出，内核只会返回 Invalid。
    for function in [
        // 前端接受：移入可空类型的局部。
        "fun f(own x: R) { val y: R? = x }",
        "fun <T> f(own x: T) { var y: T? = null; y = x }",
        // 前端 L0131、L0134：对不可变 own 形参赋值。
        "fun <T> f(own x: T) { eat(x); x = mkid(x) }",
        "fun f(own x: R) { x = R(1) }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}
