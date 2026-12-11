//! 通用投影：字段与 Borrow 形参的可写性（字段级 place 提案 K2）。Inout 实参落在跟踪槽的一级字段上时，
//! 宿主交付字段的可写规则，由内核判定（前端 `is_mutable_place`，L0134）：普通 class 的 `var` 字段在
//! 根能力不是 Shared 时可写，不要求根可变；内联 value 的 `var` 字段要求根可变；`val` 字段不可写。
//! Borrow 形参（含省略模式）跟踪为 Shared 根：移出由内核报告（L0133），独占借用不可写（L0134）。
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

const PRE: &str = "class Res(val id: Int) { fun peek(inout o: Res) {} }\n\
class Holder(var left: Res, var right: Res, val fixed: Res, var n: Int)\n\
value class VR(var a: Res, var b: Res, val c: Res)\n\
fun visit(borrow seen: Res, inout target: Res) {}\n\
fun both(inout a: Res, inout b: Res) {}\n\
fun hold(inout a: Res, h: Holder) {}\n\
fun take(own r: Holder) {}\n\
fun look(h: Holder) {}\n\
fun bump(inout n: Int) {}\n\
fun say(s: String) {}\n\
enum class Msg { Text(s: String), Quit }\n\
class LH(var xs: MutableList<Res>, val ys: MutableList<Res>)\n";

const H: &str = "val h = Holder(Res(1), Res(2), Res(3), 0);";
const VH: &str = "var h = Holder(Res(1), Res(2), Res(3), 0);";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{}\n", function.replace("$VH", VH).replace("$H", H));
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
fn field_writability_follows_the_declaration_and_the_root() {
    for (function, expected) in [
        // 普通 class 的 `var` 字段：不可变局部、Own 形参、Inout 形参上都可写。
        ("fun f() { $H both(&h.left, &h.right) }", None),
        ("fun f(own h: Holder) { visit(h.left, &h.right) }", None),
        ("fun f(inout h: Holder) { both(&h.left, &h.right) }", None),
        // 内联 value 的 `var` 字段：根可变时可写。
        ("fun f(inout p: VR) { both(&p.a, &p.b) }", None),
        // L0134 `&`：`val` 字段。
        (
            "fun f() { $VH visit(h.fixed, &h.fixed) }",
            Some(("LOAN_IMMUTABLE", 68)),
        ),
        (
            "fun f() { $VH both(&h.left, &h.fixed) }",
            Some(("LOAN_IMMUTABLE", 67)),
        ),
        (
            "fun f() { var p = VR(Res(1), Res(2), Res(3)); both(&p.a, &p.c) }",
            Some(("LOAN_IMMUTABLE", 57)),
        ),
        // L0134 `&`（前端两处，内核报首个）：内联 value 的不可变根。
        (
            "fun f() { val p = VR(Res(1), Res(2), Res(3)); both(&p.a, &p.b) }",
            Some(("LOAN_IMMUTABLE", 51)),
        ),
        (
            "fun f(own p: VR) { both(&p.a, &p.b) }",
            Some(("LOAN_IMMUTABLE", 24)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn borrowed_parameters_are_shared_roots() {
    for (function, expected) in [
        ("fun f(borrow h: Holder) { look(h); look(h) }", None),
        // enum 变体载荷不是字段，沿用成员折算为根的共享借用。
        (
            "fun f(m: Msg) { when (m) { is Msg.Text -> say(m.s); is Msg.Quit -> say(\"q\") } }",
            None,
        ),
        // L0134 `&`：Borrow 形参上的普通 class `var` 字段与整根都不可写，省略模式相同。
        (
            "fun f(borrow h: Holder) { visit(h.left, &h.right) }",
            Some(("LOAN_IMMUTABLE", 40)),
        ),
        (
            "fun f(h: Holder) { visit(h.left, &h.right) }",
            Some(("LOAN_IMMUTABLE", 33)),
        ),
        (
            "fun f(borrow h: Holder) { bump(&h.n) }",
            Some(("LOAN_IMMUTABLE", 31)),
        ),
        (
            "fun f(borrow p: VR) { both(&p.a, &p.b) }",
            Some(("LOAN_IMMUTABLE", 27)),
        ),
        // L0134 `&`（前端不另报整根的冲突）。
        (
            "fun f(borrow h: Holder) { hold(&h.left, h) }",
            Some(("LOAN_IMMUTABLE", 31)),
        ),
        // L0133 `h`：从 Borrow 形参移出。
        (
            "fun f(borrow h: Holder) { val g = h }",
            Some(("MOVE_BORROWED", 34)),
        ),
        (
            "fun f(borrow h: Holder) { take(h) }",
            Some(("MOVE_BORROWED", 31)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn an_unavailable_root_is_reported_differently_by_the_two_sides() {
    // 双方都拒绝。前端先报字段名处的 L0131（`fixed` @72、`left` @72）；内核沿用整根的现有次序，
    // 不可写先于不可用，可写的字段在 `&` 处报不可用。整根 `val r` 移出后 `&r` 同样如此。
    for (function, expected) in [
        (
            "fun f() { $H val g = h; both(&h.fixed, &h.left) }",
            Some(("LOAN_IMMUTABLE", 69)),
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
fn intrinsic_receivers_on_fields_follow_the_same_writability() {
    // 内建容器的 Inout receiver 没有 `&`：不可写时前端 L0134 标在 receiver 表达式起点，根不可用时
    // L0131 标在字段名，内核按字段是否可写选择相同的起点。
    let list = "LH(mutableListOf<Res>(), mutableListOf<Res>())";
    for (function, expected) in [
        (
            format!("fun f() {{ val h = {list}; h.xs.add(Res(1)) }}"),
            None,
        ),
        (
            "fun f(p: LH) { p.xs.add(Res(1)) }".to_string(),
            Some(("LOAN_IMMUTABLE", 15)),
        ),
        (
            "fun f(p: LH) { p.ys.clear() }".to_string(),
            Some(("LOAN_IMMUTABLE", 15)),
        ),
        (
            format!("fun f() {{ val h = {list}; h.ys.add(Res(1)) }}"),
            Some(("LOAN_IMMUTABLE", 66)),
        ),
        (
            format!("fun f() {{ var h = {list}; val g = h; h.xs.add(Res(1)) }}"),
            Some(("LOAN_UNAVAILABLE", 79)),
        ),
    ] {
        assert_eq!(judged(&function), expected, "{function}");
    }
}
