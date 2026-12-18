//! 通用投影：value class 的消费式结构解构（Guide 12）。前端的解构事实为 Consume 时，先消费整个源值
//! （跟踪槽被移出；借用形参与部分移出报告范围外），再一次性把各分量交给新绑定，移动专属分量各建
//! 一个不可变槽。Copy 模式与 `componentN()` 解构沿用原有处理。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Token(val id: Int)\n\
value class Packet(val token: Token, val n: Int)\n\
class Holder(val packet: Packet)\n\
value class Pt(val x: Int, val y: Int)\n\
fun touch(own t: Token) {}\n\
fun look(p: Packet): Boolean = true\n\
fun lookt(t: Token): Boolean = true\n\
fun mkp(): Packet = Packet(Token(1), 2)\n";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn consuming_destructuring_moves_the_source_and_owns_each_component() {
    for (function, expected) in [
        (
            "fun f(own p: Packet) { val (token, n) = p; touch(token) }",
            None,
        ),
        (
            "fun f(own p: Packet) { val (n, token) = p; touch(token) }",
            None,
        ),
        ("fun f(own p: Packet) { val (token, n) = p }", None),
        (
            "fun f(own g: Token) { val (token, n) = mkp(); touch(token); touch(g) }",
            None,
        ),
        (
            "fun f(own p: Packet) { var q = p; val (token, n) = q; q = mkp(); look(q); touch(token) }",
            None,
        ),
        // Copy 模式：源值仍可用。
        (
            "fun f(own p: Packet, own g: Token) { val q = Pt(1, 2); val (x, y) = q; touch(g) }",
            None,
        ),
        // 源值被消费（L0131 `p`），包括作用域内与条件分支中的解构。
        (
            "fun f(own p: Packet) { val (token, n) = p; look(p) }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        (
            "fun f(own p: Packet) { block { val (token, n) = p; touch(token) }; look(p) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
        (
            "fun f(own p: Packet, c: Boolean) { if (c) { val (token, n) = p }; look(p) }",
            Some(("LOAN_UNAVAILABLE", 71)),
        ),
        (
            "fun f(own p: Packet) { block { val (token, n) = p }; block { val (token, n) = p } }",
            Some(("MOVE_UNAVAILABLE", 78)),
        ),
        // 部分路径消费与循环内重复消费（L0131 `p`）。
        (
            "fun f(own p: Packet, c: Boolean) { val (token, n) = if (c) p else mkp(); look(p) }",
            Some(("LOAN_UNAVAILABLE", 78)),
        ),
        (
            "fun f(own p: Packet, c: Boolean) { while (c) { val (token, n) = p } }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        // 分量是独立的移动专属值（L0131 `token`）。
        (
            "fun f(own p: Packet) { val (token, n) = p; touch(token); touch(token) }",
            Some(("MOVE_UNAVAILABLE", 63)),
        ),
        // 借用局部持有源值期间解构（L0135 `p`）。
        (
            "fun f(own p: Packet) { borrow val b = p.token; val (token, n) = p; lookt(b) }",
            Some(("LOAN_CONFLICT", 64)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn destructuring_a_borrowed_parameter_is_rejected_by_the_kernel() {
    // L0133：Borrow 形参（Shared 根）、借用局部（SPEC-1037）与 Inout 形参（Exclusive 根，SPEC-1038）
    // 的消费式解构均由内核按 `MOVE_BORROWED` 拒绝。
    assert_eq!(
        judged("fun f(p: Packet) { val (token, n) = p; lookt(token) }"),
        Some(("MOVE_BORROWED", 36))
    );
    assert_eq!(
        judged("fun f(own h: Holder) { borrow val b = h.packet; val (token, n) = b; lookt(token) }"),
        Some(("MOVE_BORROWED", 65))
    );
    assert_eq!(
        judged("fun f(inout p: Packet) { val (token, n) = p; lookt(token) }"),
        Some(("MOVE_BORROWED", 42))
    );
}

#[test]
fn destructuring_a_field_is_a_rejected_component_move() {
    // L0132 "packet" @42：从聚合的字段中移出。
    assert_eq!(
        judged("fun f(own h: Holder) { val (token, n) = h.packet; lookt(token) }"),
        Some(("MOVE_COMPONENT", 42))
    );
}

#[test]
fn copy_destructuring_reads_tracked_initializer_and_tracks_immutable_bindings() {
    // Copy 模式解构读取 Copyable 跟踪槽（var）且解构绑定不可变（L0134）（SPEC-1042）。
    assert_eq!(
        judged("fun f() { var a = 1; a = 2; val (x, y) = Pt(a, 3) }"),
        None
    );
    assert_eq!(
        judged("fun f() { var a = 1; a = 2; val (x, y) = Pt(a, 3); x = 4 }"),
        Some(("LOAN_IMMUTABLE", 51))
    );
}
