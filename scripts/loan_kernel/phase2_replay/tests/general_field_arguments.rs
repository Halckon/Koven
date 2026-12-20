//! 通用投影：调用实参的一级字段（字段级 place 提案 K1）。跟踪槽的一级字段作为 Borrow 或 Inout 实参时
//! 以字段身份交给内核：不同字段不重叠，同一字段与整根重叠（Guide 10）。字段的可写性（K2）见
//! `general_field_writability`。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为
//! 前端诊断；偏移从 `fun f` 起算，None 为双方接受。
#[allow(dead_code)]
mod call_graph;
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend::{
    diagnostic::DiagnosticDetail, ownership_checking::kernel_projection::project_function,
};
use lang_frontend_kernel::Failure;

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
    match projection.check() {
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
fn an_unavailable_root_under_an_exclusive_field_is_reported_at_the_field_name() {
    // 前端先在实参名称处判定可用性（L0131 放在字段名 `right` @62、`left` @72），再在 `&` 处判定
    // 可变性与冲突；投影在实参求值处放置可用性检查点（SPEC-0976）。
    for (function, expected) in [
        (
            "fun f() { $H pp(h, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
        (
            "fun f() { $H val g = h; both(&h.left, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn field_receivers_and_reserved_roots_stay_out_of_scope() {
    for (function, reason) in [
        // 整根交付与失败的字段移出不同。后续嵌套求值不得重用待交付的根。
        (
            "fun take(own x: Holder, n: Int) {}\nfun read(x: Res): Int = x.id\nfun f(own h: Holder) { take(h, read(h.left)) }",
            "general: operand touches a root reserved by the same call",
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
    ] {
        let error = project(&source(function), "f").err();
        assert_eq!(error.as_deref(), Some(reason), "{function}");
    }
}

/// SPEC-1073：与同一轮正式检查的首错及借用来源逐字节对照，避免后续拒绝掩盖首错。
#[test]
fn field_delivery_checks_earlier_arguments_in_source_order() -> Result<(), String> {
    let declarations = "fun left(x: Res, own y: Res) {}\n\
        fun named(own y: Res, x: Res) {}\n\
        fun write(inout x: Res, own y: Res) {}\n\
        fun whole(x: Holder, own y: Res) {}\n\
        fun moveBoth(own x: Holder, own y: Res) {}\n\
        fun double(x: Res, own y: Res, own z: Res) {}\n\
        fun prior(x: Res, y: Res, own z: Res) {}\n\
        fun take(own x: Res) {}\n\
        fun gone(own x: Holder) {}\n\
        fun grouped(h: Holder, own x: Res, n: Int) {}\n\
        fun after(x: Res, own y: Res, n: Int) {}\n\
        fun read(x: Res): Int = x.id\n\
        fun edit(inout x: Res): Int = x.id\n\
        fun twice(own a: Int, b: Int) {}\n\
        fun nested(x: Res, n: Int) {}\n\
        fun watch(x: Holder, n: Int) {}\n\
        fun takeInt(own x: Res): Int = x.id\n\
        fun four(x: Res, own y: Res, own n: Int, k: Int) {}\n\
        fun three(x: Res, own a: Int, b: Int) {}\n\
        fun consume(own h: Holder): Int = 0\n\
        fun first(own h: Holder, own n: Int) {}\n\
        fun many(a: Res, b: Res, c: Res, own y: Res) {}";
    let overlap = Some(("L0135", "LOAN_CONFLICT"));
    let unavailable = Some(("L0131", "LOAN_UNAVAILABLE"));
    let moved = Some(("L0131", "MOVE_UNAVAILABLE"));
    let partial = Some(("L0132", "MOVE_COMPONENT"));
    let borrowed = Some(("L0133", "MOVE_BORROWED"));
    for (root, call, outcome) in [
        ("own ", "left(h.left, h.left)", overlap),
        ("own ", "named(x=(h.left), y=(h.left))", overlap),
        ("own ", "write(&h.left, h.left)", overlap),
        ("own ", "whole(h, h.left)", overlap),
        ("own ", "many(h.right, (h.left), h.left, h.left)", overlap),
        ("own ", "left(h.left, h.right)", partial),
        ("own ", "left(y=h.left, x=h.left)", partial),
        ("own ", "moveBoth(h, h.left)", moved),
        ("own ", "double(h.left, h.left, other.left)", overlap),
        (
            "own ",
            "take(moved); prior(moved, h.left, h.left)",
            unavailable,
        ),
        ("", "left(h.left, h.left)", borrowed),
        ("inout ", "left(h.left, h.left)", borrowed),
        ("own ", "whole((h), h.left)", overlap),
        ("own ", "gone(h); twice((h).n, read(h.left))", unavailable),
        ("own ", "first(h, (h).n)", moved),
        ("own ", "inown(&h.n, (h).n)", overlap),
        ("own ", "gone(h); whole((h), h.left)", unavailable),
        (
            "own ",
            "gone(h); grouped((h), h.left, read(h.left))",
            unavailable,
        ),
        (
            "own ",
            "gone(h); after(h.left, h.left, read(h.left))",
            unavailable,
        ),
        ("own ", "left((h).left, ((h).left))", overlap),
        ("own ", "left((h).left, (h).right)", partial),
        ("own ", "after(h.left, h.right, read(h.left))", partial),
        ("own ", "after(h.left, h.left, read(h.left))", overlap),
        ("own ", "after(h.left, h.right, edit(&h.left))", partial),
        ("own ", "after(h.left, h.left, edit(&h.right))", overlap),
        ("own ", "after(h.left, other.right, edit(&h.left))", partial),
        // 实际借用继续保留，只有先行完成的瞬时复制不再占用整根。
        ("own ", "nested(h.left, edit(&h.left))", overlap),
        ("own ", "nested(h.left, edit(&h.right))", None),
        ("own ", "twice((h).n, read(h.left))", None),
        ("own ", "twice((h).n, consume(h))", None),
        ("own ", "three(h.left, (h).n, read(h.left))", None),
        ("own ", "three(h.left, (h).n, consume(h))", overlap),
        (
            "own ",
            "four(h.left, h.right, (h).n, read(h.left))",
            partial,
        ),
        ("own ", "four(h.left, h.left, (h).n, read(h.left))", overlap),
        // 嵌套交付仍先查根权限，括号不改变字段身份。
        ("", "watch((h), takeInt(h.left))", borrowed),
        ("inout ", "nested((h).left, takeInt((h).left))", borrowed),
        ("own ", "watch((h), takeInt(h.left))", overlap),
        ("own ", "nested((h).left, takeInt((h).left))", overlap),
        ("own ", "nested((h).left, takeInt((h).right))", partial),
    ] {
        let source = format!(
            "{PRE}{declarations}\nfun f({root}h: Holder, own other: Holder, own moved: Res) {{ {call} }}"
        );
        call_graph::with_source(&source, |unit| {
            let body = unit.function("f")?;
            let facts = body.facts();
            let projection = project_function(
                &source,
                facts.ast,
                facts.names,
                facts.typed,
                body.declaration(),
            )
            .map_err(|reason| format!("{call}: {reason}"))?;
            let verdict = projection.check();
            let owned = unit.observe()?;
            let Some((expected, kernel)) = outcome else {
                assert!(owned.diagnostics().is_empty(), "{call}");
                assert_eq!(verdict, Ok(()), "{call}");
                return Ok(());
            };
            let first = &owned.diagnostics()[0];
            assert_eq!(first.code().to_string(), expected, "{call}");
            let conflict = if expected == "L0135" {
                let Some(DiagnosticDetail::Label(label)) = first.details().first() else {
                    panic!("缺少冲突来源：{first:?}");
                };
                assert_eq!(label.message(), "conflicting loan starts here");
                Some(host::bytes(label.span()))
            } else {
                None
            };
            let Err(Failure::Reject {
                code,
                span,
                conflict: prior,
                ..
            }) = verdict
            else {
                panic!("{call}: {verdict:?}");
            };
            assert_eq!(
                (code, span, prior),
                (kernel, host::bytes(first.primary_span()), conflict),
                "{call}"
            );
            Ok(())
        })?;
    }
    Ok(())
}
