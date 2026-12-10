//! 通用投影：调用实参的一级字段（字段级 place 提案 K1）。跟踪槽的一级字段作为 Borrow 或 Inout 实参时
//! 以字段身份交给内核：不同字段不重叠，同一字段与整根重叠（Guide 10）。字段可写性（K2）建模前，
//! Inout 字段实参只在字段为 `var`、根为可变局部时投影，其余报告范围外。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const PRE: &str = "class Res(val id: Int) { fun peek(inout o: Res) {} }\n\
class Holder(var left: Res, var right: Res, val fixed: Res, var n: Int)\n\
class Node(var inner: Holder, var other: Res)\n\
value class VR(var a: Res, var b: Res)\n\
fun ivr(inout a: Res, own p: VR) {}\n\
fun visit(borrow seen: Res, inout target: Res) {}\n\
fun both(inout a: Res, inout b: Res) {}\n\
fun pk(inout a: Res, own h: Holder) {}\n\
fun pp(own h: Holder, inout a: Res) {}\n\
fun hold(inout a: Res, h: Holder) {}\n\
fun sh(a: Res, b: Res) {}\n\
fun ownin(own a: Int, inout b: Int) {}\n\
fun inown(inout a: Int, own b: Int) {}\n\
fun valin(a: Int, inout b: Int) {}\n";

const H: &str = "var h = Holder(Res(1), Res(2), Res(3), 0);";

fn source(function: &str) -> String {
    format!("{PRE}{}\n", function.replace("$H", H))
}

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = source(function);
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn distinct_fields_do_not_overlap_and_a_field_overlaps_itself_and_its_root() {
    for (function, expected) in [
        ("fun f() { $H visit(h.left, &h.right) }", None),
        ("fun f() { $H both(&h.left, &h.right) }", None),
        ("fun f() { $H sh(h.left, h.left) }", None),
        ("fun f(inout h: Holder) { visit(h.left, &h.right) }", None),
        // 命名实参按源码次序求值。
        ("fun f() { $H both(b = &h.left, a = &h.right) }", None),
        // 移动专属 value class 根。
        (
            "fun f() { var p = VR(Res(1), Res(2)); both(&p.a, &p.b) }",
            None,
        ),
        // Copyable 字段复制给 own 形参是瞬时读取，之后的独占借用不冲突。
        ("fun f() { $H ownin(h.n, &h.n) }", None),
        // L0135 `&`：同一字段先共享或独占、再独占。
        (
            "fun f() { $H visit(h.left, &h.left) }",
            Some(("LOAN_CONFLICT", 67)),
        ),
        (
            "fun f() { $H both(&h.left, &h.left) }",
            Some(("LOAN_CONFLICT", 67)),
        ),
        (
            "fun f() { $H valin(h.n, &h.n) }",
            Some(("LOAN_CONFLICT", 64)),
        ),
        (
            "fun f(inout h: Holder) { visit(h.right, &h.right) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
        // L0135 `h`：字段独占之后交付或共享整根。
        (
            "fun f() { $H pk(&h.right, h) }",
            Some(("LOAN_CONFLICT", 66)),
        ),
        (
            "fun f() { $H hold(&h.right, h) }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        (
            "fun f() { $H both(b = &h.left, a = &h.left) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        (
            "fun f() { var p = VR(Res(1), Res(2)); ivr(&p.a, p) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        // L0131 `left`：根已移出时字段共享借用不可用。
        (
            "fun f() { $H val g = h; visit(h.left, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn an_unavailable_root_under_an_exclusive_field_is_reported_at_the_marker() {
    // 双方都拒绝；前端把 L0131 放在字段名（`right` @62、`left` @72），内核与整根 `&r` 的现有约定
    // 相同，放在 `&`。主区间差异在对照中可见。
    for (function, expected) in [
        (
            "fun f() { $H pp(h, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 59)),
        ),
        (
            "fun f() { $H val g = h; both(&h.left, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 69)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn exclusive_fields_without_proven_writability_stay_out_of_scope() {
    for (function, reason) in [
        // L0134：`val` 字段。
        (
            "fun f() { $H visit(h.fixed, &h.fixed) }",
            "general: inout field needs field writability",
        ),
        (
            "fun f() { $H both(&h.left, &h.fixed) }",
            "general: inout field needs field writability",
        ),
        // 前端接受：普通 class 的不可变根上 `var` 字段可写，留待 K2。
        (
            "fun f(own h: Holder) { visit(h.left, &h.right) }",
            "general: inout field needs field writability",
        ),
        // 前端接受：字段 receiver 与多级字段仍折算为整根共享借用，与同根的字段独占同在一次调用中
        // 会被误判为冲突，报告范围外。
        (
            "fun f() { $H h.left.peek(&h.right) }",
            "general: folded member and exclusive field on one root",
        ),
        (
            "fun f() { var n = Node(Holder(Res(1), Res(2), Res(3), 0), Res(4)); visit(n.inner.left, &n.other) }",
            "general: folded member and exclusive field on one root",
        ),
        // L0135 `n`：独占字段之后复制同一字段，求值顺序未建模。
        (
            "fun f() { $H inown(&h.n, h.n) }",
            "general: operand touches a root reserved by the same call",
        ),
    ] {
        let error = project(&source(function), "f").err();
        assert_eq!(error.as_deref(), Some(reason), "{function}");
    }
}
