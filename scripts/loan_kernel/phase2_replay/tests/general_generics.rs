//! 通用投影：泛型函数。类型参数的资源性在函数体内未定，前端析构规划对未定资源性取保守默认（不按
//! ASAP 析构）；宿主同样按词法资源处理。内核的移动与借用判定不区分两类移动专属类型，因此结论只取决于
//! 类型参数是否 Copyable。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端
//! 诊断（码、主区间文本）；偏移从被测函数的 `fun` 起算，None 为双方接受。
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
fun <T> eat(own x: T) {}\n\
fun <T> see(x: T): Boolean = true\n\
fun <T> poke(inout x: T) {}\n\
fun <T> keep(x: T): borrow T from x = x\n";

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
fn values_of_a_type_parameter_are_tracked_like_move_only_values() {
    // 若把未定资源性的类型当作 Copyable，重复移出等拒绝例会被静默接受。
    for (function, expected) in [
        ("fun <T> f(own x: T) { eat(x) }", None),
        ("fun <T> f(own x: T): T = x", None),
        (
            "fun <T> f(own a: T, own b: T) { var k = a; k = b; eat(k) }",
            None,
        ),
        // L0131 "x" @34
        (
            "fun <T> f(own x: T) { eat(x); eat(x) }",
            Some(("MOVE_UNAVAILABLE", 34)),
        ),
        // L0131 "x" @34
        (
            "fun <T> f(own x: T) { eat(x); see(x) }",
            Some(("LOAN_UNAVAILABLE", 34)),
        ),
        // L0131 "x" @57
        (
            "fun <T> f(own x: T, c: Boolean) { if (c) { eat(x) }; see(x) }",
            Some(("LOAN_UNAVAILABLE", 57)),
        ),
        // L0131 "x" @43
        (
            "fun <T> f(own x: T): T { val y = x; return x }",
            Some(("MOVE_UNAVAILABLE", 43)),
        ),
        // L0131 "b" @54
        (
            "fun <T> f(own a: T, own b: T) { var k = a; k = b; eat(b) }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
        // L0131 "x" @50
        (
            "fun <T> f(own x: T, c: Boolean) { while (c) { eat(x) } }",
            Some(("MOVE_UNAVAILABLE", 50)),
        ),
        // L0131 "x" @45
        (
            "fun <T> f(own x: T) { val l = listOf(x); eat(x) }",
            Some(("MOVE_UNAVAILABLE", 45)),
        ),
        // L0131 "y" @55
        (
            "fun <T, U> f(own x: T, own y: U) { eat(y); eat(x); see(y) }",
            Some(("LOAN_UNAVAILABLE", 55)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn inout_parameters_loops_and_borrow_locals_compose_with_type_parameters() {
    for (function, expected) in [
        ("fun <T> f(inout x: T) { poke(&x); see(x) }", None),
        (
            "fun <T> f(own l: List<T>) { for (e in l) { see(e) }; eat(l) }",
            None,
        ),
        (
            "fun <T> f(own x: T) { borrow val b = keep(x); see(b); eat(x) }",
            None,
        ),
        // L0131 "y" @45
        (
            "fun <T> f(inout x: T, own y: T) { x = y; see(y) }",
            Some(("LOAN_UNAVAILABLE", 45)),
        ),
        // L0135 "l" @47
        (
            "fun <T> f(own l: List<T>) { for (e in l) { eat(l) } }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        // L0135 "x" @50
        (
            "fun <T> f(own x: T) { borrow val b = keep(x); eat(x); see(b) }",
            Some(("LOAN_CONFLICT", 50)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn copyable_bounds_and_borrowed_moves_keep_their_existing_handling() {
    // `T : Copyable` 的值可以重复交付：无跟踪槽，前端接受。
    let source = format!("{PRE}fun <T : Copyable> f(own x: T) {{ eat(x); eat(x) }}\n");
    assert_eq!(project(&source, "f").expect("Copyable 约束").tracked, 0);
    // 从 Borrow 形参移出（L0133 "x" @22）由内核拒绝：Borrow 形参是 Shared 根。
    assert_eq!(
        judged("fun <T> f(x: T) { eat(x) }"),
        Some(("MOVE_BORROWED", 22))
    );
}
