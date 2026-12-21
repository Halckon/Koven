//! 分量移出（剩余分组 6）。Guide 08、12 禁止部分移动：消费移动专属的字段或元素投影为内核的
//! `Op::MoveComponent`。前端先报根不可用（L0131）与借用冲突（L0135），再按分量报 L0132（拥有根的
//! 字段）、L0133（Inout 与 Borrow 根的字段）、L0136（元素）；字段的区间是最外层成员名，元素是整个
//! 下标表达式。期望值逐例经前端核对，注释为前端诊断，偏移从 `fun f` 起算。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val n: Int)\n\
class H(val r: R, var s: R)\n\
class G(val h: H)\n\
value class V(val r: R)\n\
fun eat(own r: R) {}\n\
fun eath(own h: H) {}\n\
fun lookh(h: H) {}\n\
fun keep(h: H): borrow H from h = h\n\
fun keepx(xs: MutableList<R>): borrow MutableList<R> from xs = xs\n\
fun lookx(xs: MutableList<R>) {}\n\
fun eatx(own xs: MutableList<R>) {}\n\
fun lookr(r: R) {}\n\
fun keepr(r: R): borrow R from r = r\n\
fun mk(): H = H(R(1), R(2))\n\
class N(val r: R?)\n\
fun eatn(own n: N) {}\n\
class L(val xs: MutableList<R>)\n\
fun pick(own r: R): Int = 0\n\
fun boom(): Nothing = boom()\n\
value class W(val r: R)\n\
fun eatw(own w: W) {}\n\
fun eatxx(own xss: MutableList<MutableList<R>>) {}\n";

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
fn component_moves_are_rejected_by_component_and_root() {
    for (function, expected) in [
        // L0132 "r"：拥有根的字段，含多级字段、value class、括号与各种消费位置。
        (
            "fun f(own h: H) { eat(h.r); lookh(h) }",
            ("MOVE_COMPONENT", 24),
        ),
        ("fun f(own g: G) { eat(g.h.r) }", ("MOVE_COMPONENT", 26)),
        ("fun f(own g: G) { eath(g.h) }", ("MOVE_COMPONENT", 25)),
        ("fun f(own v: V) { eat(v.r) }", ("MOVE_COMPONENT", 24)),
        ("fun f(own h: H) { eat((h).r) }", ("MOVE_COMPONENT", 26)),
        ("fun f(own h: H) { eat((h.r)) }", ("MOVE_COMPONENT", 25)),
        ("fun f(own h: H) { val x = h.r }", ("MOVE_COMPONENT", 28)),
        (
            "fun f(own h: H) { val y: R? = h.r }",
            ("MOVE_COMPONENT", 32),
        ),
        (
            "fun f(own h: H) { var x = R(1); x = h.r }",
            ("MOVE_COMPONENT", 38),
        ),
        (
            "fun f(own h: H, c: Boolean) { if (c) { eat(h.r) } }",
            ("MOVE_COMPONENT", 45),
        ),
        (
            "fun f(own h: H, d: Boolean) { val y = if (d) h.r else R(1) }",
            ("MOVE_COMPONENT", 47),
        ),
        // L0133 "r"：Inout 根的字段；lambda 体内的捕获根同样。
        ("fun f(inout h: H) { eat(h.r) }", ("MOVE_BORROWED", 26)),
        (
            "fun f(own h: H) { val k = { eat(h.r) } }",
            ("MOVE_BORROWED", 34),
        ),
        // L0136：元素，不论根与下标。
        (
            "fun f(own xs: MutableList<R>) { eat(xs[0]) }",
            ("MOVE_ELEMENT", 36),
        ),
        ("fun f(xs: List<R>) { eat(xs[0]) }", ("MOVE_ELEMENT", 25)),
        (
            "fun f(inout xs: MutableList<R>) { val y = xs[0] }",
            ("MOVE_ELEMENT", 42),
        ),
        (
            "fun f(own xs: MutableList<R>, i: Int) { eat(xs[i]) }",
            ("MOVE_ELEMENT", 44),
        ),
        (
            "fun f(own xs: MutableList<MutableList<R>>) { eat(xs[0][1]) }",
            ("MOVE_ELEMENT", 49),
        ),
    ] {
        assert_eq!(judged(function), Some(expected), "{function}");
    }
}

#[test]
fn element_unavailability_points_to_the_root_but_conflicts_cover_the_index() {
    let head = "fun f() { var xs = mutableListOf(R(1)); ";
    for (body, code, marked) in [
        (
            "eatx(xs); borrow val b = xs[0]; lookr(b)",
            "LOAN_UNAVAILABLE",
            "xs",
        ),
        (
            "eatx(xs); val b = xs[0]; lookr(b)",
            "MOVE_UNAVAILABLE",
            "xs",
        ),
        // L0135：闭包持有独占借用，冲突发生在元素读取处。
        (
            "val g = { xs = mutableListOf(R(1)) }; borrow val b = xs[0]; g(); lookr(b)",
            "LOAN_CONFLICT",
            "xs[0]",
        ),
        ("val b = xs[0]; lookr(b)", "MOVE_ELEMENT", "xs[0]"),
        ("borrow val b = xs[0]; lookr(b)", "MOVE_ELEMENT", "xs[0]"),
    ] {
        let source = format!("{PRE}{head}{body} }}\n");
        let start = source.rfind("xs[0]").unwrap();
        let projection = project(&source, "f").unwrap_or_else(|err| panic!("{body}: {err}"));
        let Err(Failure::Reject {
            code: actual, span, ..
        }) = projection.check()
        else {
            panic!("应拒绝元素读取或移出：{body}");
        };
        assert_eq!(
            (actual, span.start, span.end),
            (code, start, start + marked.len()),
            "{body}"
        );
    }
}

#[test]
fn an_unavailable_or_borrowed_root_is_reported_first() {
    for (function, expected) in [
        // L0131 "r"、"s"、"xs"：根已移出（含条件移出）。
        (
            "fun f(own h: H) { eath(h); eat(h.r) }",
            ("MOVE_UNAVAILABLE", 33),
        ),
        (
            "fun f(own h: H, c: Boolean) { if (c) { eath(h) }; eat(h.s) }",
            ("MOVE_UNAVAILABLE", 56),
        ),
        (
            "fun f(own xs: MutableList<R>) { eatx(xs); eat(xs[0]) }",
            ("MOVE_UNAVAILABLE", 46),
        ),
        // 声明、赋值与 `!!` 位置同样（L0131 "r"）：被拒绝的分量不再按整根求值。
        (
            "fun f(own h: H) { eath(h); val x = h.r }",
            ("MOVE_UNAVAILABLE", 37),
        ),
        (
            "fun f(own h: H) { eath(h); var x = R(1); x = h.r }",
            ("MOVE_UNAVAILABLE", 47),
        ),
        (
            "fun f(own n: N) { eatn(n); val y = n.r!! }",
            ("MOVE_UNAVAILABLE", 37),
        ),
        // L0135：借用局部持有整根或同一字段；持有另一字段时只剩分量移出（L0132 "r"）。
        (
            "fun f(own h: H) { borrow val b = keep(h); eat(h.r); lookh(b) }",
            ("LOAN_CONFLICT", 48),
        ),
        (
            "fun f(own h: H) { borrow val b = keepr(h.r); eat(h.r); lookr(b) }",
            ("LOAN_CONFLICT", 51),
        ),
        (
            "fun f(own h: H) { borrow val b = keepr(h.s); eat(h.r); lookr(b) }",
            ("MOVE_COMPONENT", 51),
        ),
        (
            "fun f(own xs: MutableList<R>) { borrow val b = keepx(xs); eat(xs[0]); lookx(b) }",
            ("LOAN_CONFLICT", 62),
        ),
    ] {
        assert_eq!(judged(function), Some(expected), "{function}");
    }
}

#[test]
fn a_rejected_component_move_is_the_first_diagnostic() {
    // 被拒绝的移出视为未发生，之后的诊断只是后续（L0132 在前，再 L0131）。
    for (function, expected) in [
        (
            "fun f(own h: H) { eat(h.r); eat(h.r) }",
            ("MOVE_COMPONENT", 24),
        ),
        (
            "fun f(own h: H) { eat(h.r); eath(h); eath(h) }",
            ("MOVE_COMPONENT", 24),
        ),
        (
            "fun f(own h: H) { eat(h.r); eath(h) }",
            ("MOVE_COMPONENT", 24),
        ),
        (
            "fun f(own h: H) { val x = h.r; eath(h) }",
            ("MOVE_COMPONENT", 28),
        ),
        ("fun f(own n: N) { val y = n.r!! }", ("MOVE_COMPONENT", 28)),
        (
            "fun f(own h: H) { var x = R(1); x = h.r; eat(x); eat(x) }",
            ("MOVE_COMPONENT", 38),
        ),
        (
            "fun f(own h: H, own k: H) { eat(h.r); eath(k); eath(k) }",
            ("MOVE_COMPONENT", 34),
        ),
        (
            "fun f(own xs: MutableList<R>, own r: R) { eat(xs[0]); eat(r); eat(r) }",
            ("MOVE_ELEMENT", 46),
        ),
    ] {
        assert_eq!(judged(function), Some(expected), "{function}");
    }
}

#[test]
fn other_component_shapes_stay_out_of_scope() {
    for function in [
        // 临时值根：没有跟踪槽可标注（前端 L0132）。
        "fun f(own h: H) { eat(mk().r); eath(h) }",
        // 字段与元素混合的链（前端对 `xs[0].r` 未给出结构化诊断）。
        "fun f(own xs: MutableList<H>) { eat(xs[0].r) }",
        // 字段链之上的元素（前端 L0136 "l.xs[0]"）：元素链只沿下标走到根。
        "fun f(own l: L) { eat(l.xs[0]) }",
        // 非字段成员（前端 L0132 "value"）：只投影字段 projection。
        "fun f(own b: Box<W>) { eatw(b.value) }",
        // 下标读取跟踪值（前端 L0131 在下标内的 `r`）或含 Nothing（前端接受）：下标不逐项投影。
        "fun f(own xs: MutableList<R>, own r: R) { eat(r); eat(xs[pick(r)]) }",
        "fun f(own xs: MutableList<R>) { eat(xs[boom()]) }",
        // 括号根的元素链：根不可用时前端标在根名（L0131 @48 "xs"），其余标在整个下标表达式。
        "fun f(own xs: MutableList<R>) { eatx(xs); eat((xs)[0]) }",
        // 括号在链中间（前端 L0131 @62 "xss"，标在根名）。
        "fun f(own xss: MutableList<MutableList<R>>) { eatxx(xss); eat((xss[0])[1]) }",
        "fun f(own xss: MutableList<MutableList<R>>) { eatxx(xss); eat(((xss[0]))[1]) }",
    ] {
        let source = format!("{PRE}{function}\n");
        assert_eq!(
            project(&source, "f").err().as_deref(),
            Some("general: moves a component of a value"),
            "{function}"
        );
    }
}

#[test]
fn component_moves_inside_loops_are_reported_in_the_first_round() {
    // SPEC-1009：分量移出可达即在首轮被拒绝。前端首轮已有诊断时不报回边上的移出，内核的循环报告
    // 次序（SPEC-0978）首轮有拒绝时同样取首轮：只报分量（L0132），不报回边上的 `x`。
    for (function, expected) in [
        (
            "fun f(own h: H, own x: R, c: Boolean) { while (c) { eat(x); eat(h.r) } }",
            Some(("MOVE_COMPONENT", 66)),
        ),
        (
            "fun f(own h: H, c: Boolean) { while (c) { eat(h.r) } }",
            Some(("MOVE_COMPONENT", 48)),
        ),
        // while 条件每轮都求值。
        (
            "fun f(own h: H, own x: R) { while (pick(x) + pick(h.r) > 0) { } }",
            Some(("MOVE_COMPONENT", 52)),
        ),
        (
            "fun f(own x: R, own h: H) { while (pick(x) > 0 && pick(h.r) > 0) { } }",
            Some(("MOVE_COMPONENT", 57)),
        ),
        // 回边上的移出与分量移出在不同分支。
        (
            "fun f(own h: H, own x: R, c: Boolean) { while (c) { if (c) { eat(x) } else { eat(h.r) } } }",
            Some(("MOVE_COMPONENT", 83)),
        ),
    ] {
        let source = format!("{PRE}{function}\n");
        let base = source.rfind("fun f").expect("测试函数");
        let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
        let verdict = match projection.check() {
            Ok(()) => None,
            Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
            Err(other) => panic!("{function}: {other:?}"),
        };
        assert_eq!(verdict, expected, "{function}");
    }
}

#[test]
fn enum_variants_are_values_not_components() {
    // `E.A` 是非 Copyable 枚举的无参变体：成员语法引用的是一个新值，不是某个根的分量。消费它
    // 不构成部分移动，函数应交给内核判定（前端接受前三例；第四例前端 L0131 @30 第二个 `r`）。
    for (function, expected) in [
        ("fun f(own r: R) { val e = E.A; eat(r) }", None),
        ("fun f(own r: R): E { eat(r); return E.A }", None),
        ("fun f(own r: R) { eate(E.A); eat(r) }", None),
        (
            "fun f(own r: R) { eat(r); eat(r); eate(E.A) }",
            Some(("MOVE_UNAVAILABLE", 30)),
        ),
        // 字段名恰与变体同名：`h.A` 解析到字段而不是变体，仍是分量（前端 L0132 @26 "A"）。
        (
            "fun f(own h: HA) { eate(h.A) }",
            Some(("MOVE_COMPONENT", 26)),
        ),
    ] {
        let source = format!(
            "{PRE}enum class E {{ A, B(r: R) }}\nclass HA(val A: E)\nfun eate(own e: E) {{}}\n{function}\n"
        );
        let base = source.rfind("fun f").expect("测试函数");
        let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
        assert!(projection.tracked > 0, "{function}");
        let judged = match projection.check() {
            Ok(()) => None,
            Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
            Err(other) => panic!("{function}: {other:?}"),
        };
        assert_eq!(judged, expected, "{function}");
    }
}
