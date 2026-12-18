//! 通用投影：MoveOnly 的 Inout 形参是调用者已初始化 place 的独占绑定（Guide 10）。宿主把它投影为
//! 入口已初始化、可变、不由本函数析构的根槽：整值替换、读取、`&` 再借用与同一调用内的冲突交给内核；
//! 从中移出（L0133）报告范围外。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，
//! 注释为前端诊断（码、主区间文本）；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val id: Int)\n\
class H(val r: R, val q: R)\n\
fun take(own r: R) {}\n\
fun look(r: R): Boolean = true\n\
fun poke(inout r: R): Boolean = true\n\
fun two(a: R, inout b: R) {}\n\
fun pk2(inout a: R, inout b: R) {}\n\
fun lookh(h: H): Boolean = true\n\
fun pokeh(inout h: H) {}\n\
fun takeh(own h: H) {}\n\
fun view(h: H): borrow R from h = h.r\n\
fun mk(): R = R(1)\n";

/// 首个拒绝的码与相对 `fun f` 的偏移；范围外时 panic。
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
fn an_inout_parameter_is_replaced_read_and_reborrowed_in_place() {
    // 形参从入口起持有值，替换不要求先移出；若投影成未初始化或不可变的槽，这些接受例会被拒绝。
    for function in [
        "fun f(inout p: R) { p = R(1) }",
        "fun f(inout p: R) { p = mk(); p = mk(); look(p) }",
        "fun f(inout p: R, c: Boolean) { if (c) { p = R(1) }; look(p) }",
        "fun f(inout p: R) { while (look(p)) { p = R(2) } }",
        "fun f(inout p: R) { poke(&p); look(p) }",
        "fun f(inout p: R) { poke(&p); poke(&p) }",
        "fun f(inout p: R) { val b = look(p) && poke(&p) }",
        "fun f(inout p: R, own h: R) { p = h; look(p) }",
        "fun f(inout p: R, own h: R) { two(h, &p); take(h) }",
        "fun f(inout h: H) { borrow val x = h.r; look(x); h = H(R(1), R(2)) }",
        "fun f(inout h: H) { look(h.r); lookh(h) }",
    ] {
        assert_eq!(judged(function), None, "{function}");
    }
}

#[test]
fn conflicts_and_moved_sources_are_judged_by_the_kernel() {
    for (function, expected) in [
        // L0131 "h" @42：替换移入了 h。
        (
            "fun f(inout p: R, own h: R) { p = h; take(h) }",
            Some(("MOVE_UNAVAILABLE", 42)),
        ),
        // L0131 "h" @41
        (
            "fun f(inout p: R, own h: R) { p = h; p = h }",
            Some(("MOVE_UNAVAILABLE", 41)),
        ),
        // L0135 "&" @27：同一调用中先 shared 后 exclusive。
        (
            "fun f(inout p: R) { two(p, &p) }",
            Some(("LOAN_CONFLICT", 27)),
        ),
        // L0135 "&" @28
        (
            "fun f(inout p: R) { pk2(&p, &p) }",
            Some(("LOAN_CONFLICT", 28)),
        ),
        // L0135 "h" @40：借用局部持有期间替换根。
        (
            "fun f(inout h: H) { borrow val x = h.r; h = H(R(1), R(2)); look(x) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
        // L0135 "&" @46
        (
            "fun f(inout h: H) { borrow val x = h.r; pokeh(&h); look(x) }",
            Some(("LOAN_CONFLICT", 46)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn moving_out_of_an_inout_parameter_is_rejected_by_the_kernel() {
    // SPEC-1038：内核已按 `Root::Exclusive` 拒绝从 `inout` 形参移出（`MOVE_BORROWED`，对应前端 L0133），
    // 不再记为范围外。
    for (function, expected) in [
        ("fun f(inout p: R) { take(p) }", Some(("MOVE_BORROWED", 25))),
        (
            "fun f(inout p: R) { val k = p }",
            Some(("MOVE_BORROWED", 28)),
        ),
        (
            "fun f(inout p: R): R { return p }",
            Some(("MOVE_BORROWED", 30)),
        ),
        ("fun f(inout p: R) { p = p }", Some(("MOVE_BORROWED", 24))),
        (
            "fun f(inout h: H) { takeh(h) }",
            Some(("MOVE_BORROWED", 26)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
    // SPEC-1041：Borrow 形参（`Root::Shared`）直接赋值由内核报 LOAN_IMMUTABLE（前端 L0134）。
    assert_eq!(
        judged("fun f(p: R) { p = R(1) }"),
        Some(("LOAN_IMMUTABLE", 14))
    );
    // 不可变写入代理（copyable_shared_proxy）追加合成 Copyable 类型时须同步对齐 type_ids，
    // 避免后续新移动专属类型 `H` 在连续初始化 `val b = a` 时索引错位或越界 panic。
    assert_eq!(
        judged("fun f(p: R) { p = R(1); val a = H(R(2), R(3)); val b = a }"),
        Some(("LOAN_IMMUTABLE", 14))
    );
}

#[test]
fn moving_a_field_of_an_inout_parameter_is_rejected() {
    // L0133 "r" @27：Inout 根的字段不能移出。
    assert_eq!(
        judged("fun f(inout h: H) { take(h.r) }"),
        Some(("MOVE_BORROWED", 27))
    );
}

#[test]
fn a_moved_root_passed_inout_is_reported_at_its_name_before_writability() {
    // SPEC-0976：带 `&` 的实参，前端先在名称处判定可用（L0131 @49 `r`），之后才判可写（L0134 在 `&`）。
    for (function, expected) in [
        (
            "fun f(c: Boolean) { val r = R(1); take(r); poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 49)),
        ),
        (
            "fun f(c: Boolean) { var r = R(1); take(r); poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 49)),
        ),
        // 循环体首轮根仍可用：前端先报不可变（L0134 @51 `&`），回边上的移出不再报告。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { poke(&r); take(r) } }",
            Some(("LOAN_IMMUTABLE", 51)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_possibly_moved_root_passed_inout_is_reported_at_its_name_before_writability() {
    // SPEC-1003：分支合流后的可能移出同样先在名称处判可用（前端 L0131）。首轮忽略回边，首轮的可能
    // 移出只来自分支合流；首轮根仍可用时照旧先报不可变（上一测试的循环例）。
    for (function, expected) in [
        (
            "fun f(c: Boolean) { val r = R(1); if (c) { take(r) }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 60)),
        ),
        // 跳出循环的移出在循环后合流。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { take(r); break }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 70)),
        ),
        // 循环体内的分支合流，首轮即可能移出。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { if (c) { take(r) }; poke(&r) } }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
        // 移出后跳出循环：首轮 `&r` 处根仍可用，先报不可变（L0134 @78 `&`）。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { if (c) { take(r); break }; poke(&r) } }",
            Some(("LOAN_IMMUTABLE", 78)),
        ),
        // 回边带来的可能移出在循环之后的 `&r`：前端报移出处 @69 与名称 @83；循环之后的代码看到一轮
        // 循环体中的移出，先在名称处报不可用（SPEC-1004）。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { look(r); if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 83)),
        ),
        // 不可写字段：前端 L0131 标在字段名 `q` @72。
        (
            "fun f(c: Boolean) { var h = H(R(1), R(2)); if (c) { takeh(h) }; poke(&h.q) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
        // 同一调用的两个 `&r` 与前置的共享实参。
        (
            "fun f(c: Boolean) { val r = R(1); if (c) { take(r) }; pk2(&r, &r) }",
            Some(("LOAN_UNAVAILABLE", 59)),
        ),
        (
            "fun f(c: Boolean) { val r = R(1); val s = R(2); if (c) { take(r) }; two(s, &r) }",
            Some(("LOAN_UNAVAILABLE", 76)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
