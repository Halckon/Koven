//! 通用投影：不可变 handle 上的 Inout receiver（字段级 place 提案 K3）。Guide 08：普通 class 的不可变
//! handle 可在 owner 可独占时调用 Inout method，callee 修改的是 payload（前端
//! `is_mutable_receiver_place`，L0134）。宿主以 `Argument.receiver` 标出根类型为普通 class 的 Inout
//! receiver，内核只要求根能力不是 `Shared`；内联 value 的 receiver 与显式 `&p` 仍要求根可变。
//! 期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，
//! None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const PRE: &str = "class Res(val id: Int)\n\
class Parser(var pos: Int, var r: Res) {\n\
    inout fun step() {}\n\
    inout fun feed(borrow o: Parser) {}\n\
    inout fun eat(own o: Parser) {}\n\
    inout fun swap(inout o: Parser) {}\n\
    inout fun skip(n: Int) {}\n\
    fun peek(): Int = 0\n\
}\n\
value class VP(var a: Res) {\n\
    inout fun shift() {}\n\
}\n\
fun take(own p: Parser) {}\n\
fun mkOpt(): Parser? = null\n";

const P: &str = "val p = Parser(0, Res(1));";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{}\n", function.replace("$P", P));
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

fn judged(function: &str) -> Option<(&'static str, usize)> {
    projected(function).unwrap_or_else(|e| panic!("{function}: {e}"))
}

#[test]
fn a_class_handle_receiver_needs_only_a_non_shared_root() {
    for (function, expected) in [
        // 普通 class：`val` 局部、Own 形参、Inout 形参上都可调用 Inout method。
        ("fun f() { $P p.step() }", None),
        ("fun f(own p: Parser) { p.step() }", None),
        ("fun f(inout p: Parser) { p.step() }", None),
        ("fun f() { $P p.step(); p.step(); take(p) }", None),
        // Borrow receiver 不带标志。
        ("fun f() { $P p.peek(); take(p) }", None),
        ("fun f() { $P val q = Parser(1, Res(2)); p.feed(q) }", None),
        // L0134 `p`：Borrow 形参（含省略模式）的根能力是 Shared。
        (
            "fun f(borrow p: Parser) { p.step() }",
            Some(("LOAN_IMMUTABLE", 26)),
        ),
        (
            "fun f(p: Parser) { p.step() }",
            Some(("LOAN_IMMUTABLE", 19)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn an_inline_value_receiver_still_needs_a_mutable_root() {
    for (function, expected) in [
        ("fun f() { var v = VP(Res(1)); v.shift() }", None),
        ("fun f(inout v: VP) { v.shift() }", None),
        // L0134 `v`。
        (
            "fun f() { val v = VP(Res(1)); v.shift() }",
            Some(("LOAN_IMMUTABLE", 30)),
        ),
        (
            "fun f(own v: VP) { v.shift() }",
            Some(("LOAN_IMMUTABLE", 19)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_class_handle_receiver_keeps_availability_and_conflicts() {
    for (function, expected) in [
        // L0131 `p`：handle 已移出。
        (
            "fun f() { $P take(p); p.step() }",
            Some(("LOAN_UNAVAILABLE", 46)),
        ),
        (
            "fun f(c: Boolean) { $P if (c) { take(p) }; p.step() }",
            Some(("LOAN_UNAVAILABLE", 67)),
        ),
        (
            "fun f(own p: Parser) { val q = p; q.step(); p.step() }",
            Some(("LOAN_UNAVAILABLE", 44)),
        ),
        // L0135 `p`：receiver 的独占借用持续到调用结束。
        ("fun f() { $P p.feed(p) }", Some(("LOAN_CONFLICT", 44))),
        ("fun f() { $P p.eat(p) }", Some(("LOAN_CONFLICT", 43))),
        // L0134 `&`：显式 `&p` 不是 receiver，仍要求根可变（Guide 10 禁止替换整个 handle）。
        ("fun f() { $P p.swap(&p) }", Some(("LOAN_IMMUTABLE", 44))),
        (
            "fun f() { $P val q = Parser(1, Res(2)); p.swap(&q) }",
            Some(("LOAN_IMMUTABLE", 71)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn receiver_calls_that_read_the_receiver_root_follow_the_existing_rules() {
    // K3 不实现 Guide 10 的两阶段借用：receiver 在调用开始时立即独占。实参是调用时，读取 receiver
    // 根报告范围外（前端对 `p.skip(p.peek())` 接受）。
    let error = projected("fun f() { $P p.skip(p.peek()) }").expect_err("范围外");
    assert!(
        error.contains("operand touches a root reserved by the same call"),
        "{error}"
    );
    // 实参是同根字段时按 K1 的字段实参投影，与 `var p` 相同：前端 L0135 `p.pos` @44（与 Guide 10
    // 的两阶段规定不一致，另行记录），内核在字段名报冲突，即 K1 已知的主区间差异。
    for (function, expected) in [
        ("fun f() { $P p.skip(p.pos) }", Some(("LOAN_CONFLICT", 46))),
        (
            "fun f() { var p = Parser(0, Res(1)); p.skip(p.pos) }",
            Some(("LOAN_CONFLICT", 46)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_smart_cast_nullable_handle_is_judged_by_the_receiver_type() {
    // 前端按 receiver 表达式的类型（智能转换后为 `Parser`，并剥去可空）判定是否普通 class，不看局部
    // 的声明类型 `Parser?`。
    for (function, expected) in [
        (
            "fun f() { val p: Parser? = mkOpt(); if (p != null) { p.step() } }",
            None,
        ),
        (
            "fun f(own p: Parser?) { if (p == null) { return }; p.step() }",
            None,
        ),
        (
            "fun f() { val p: Parser? = mkOpt(); if (p != null) { p.step(); take(p) } }",
            None,
        ),
        // L0131 `p`。
        (
            "fun f() { val p: Parser? = mkOpt(); if (p != null) { take(p); p.step() } }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
