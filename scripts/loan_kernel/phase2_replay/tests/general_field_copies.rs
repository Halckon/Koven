//! 通用投影：字段复制。跟踪槽一级 Copyable 字段作为值实参是复制，投影为带字段的 Own 实参：内核只按
//! 同一调用中已生效、与之重叠的 Inout 判定冲突（L0135），根须可用（L0131）；复制不移出根，也不是从
//! 借用根移出。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从
//! `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const PRE: &str = "class R(val id: Int)\n\
class C(var n: Int, var m: Int, val k: Int, var r: R) { inout fun step(own k: Int) {} }\n\
fun inown(inout a: Int, own b: Int) {}\n\
fun ownin(own a: Int, inout b: Int) {}\n\
fun mutc(inout c: C, own b: Int) {}\n\
fun ownc(own b: Int, inout c: C) {}\n\
fun takec(own c: C, own b: Int) {}\n\
fun ownt(own b: Int, own c: C) {}\n\
fun take(own b: Int) {}\n\
fun look(c: C) {}\n\
fun lookn(n: Int) {}\n";

const C: &str = "val c = C(1, 2, 3, R(1));";
const VAR_C: &str = "var c = C(1, 2, 3, R(1));";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{}\n", function.replace("$VC", VAR_C).replace("$C", C));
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
fn a_field_copy_conflicts_only_with_an_earlier_overlapping_inout() {
    for (function, expected) in [
        // 原先报告范围外（操作数触及同一调用保留的根）。
        ("fun f() { $C inown(&c.n, c.m) }", None),
        ("fun f() { $C inown(&c.n, c.k) }", None),
        ("fun f(inout c: C) { inown(&c.n, c.m) }", None),
        // L0135 `n`。
        (
            "fun f() { $C inown(&c.n, c.n) }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        (
            "fun f(inout c: C) { inown(&c.n, c.n) }",
            Some(("LOAN_CONFLICT", 34)),
        ),
        ("fun f() { $VC mutc(&c, c.n) }", Some(("LOAN_CONFLICT", 47))),
        // L0134 `&`：可写性先于冲突。
        ("fun f() { $C mutc(&c, c.n) }", Some(("LOAN_IMMUTABLE", 41))),
        // 复制先于独占借用完成：前端接受。
        ("fun f() { $C ownin(c.n, &c.n) }", None),
        ("fun f() { $VC ownc(c.n, &c) }", None),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_copy_after_an_inout_receiver_of_its_root_stays_out_of_scope() {
    // 前端接受：receiver 在实参求值之后才激活（两阶段），复制不留下借用；内核把 receiver 当作已生效的
    // Inout，会误拒。receiver 的保留与激活未建模，报告范围外。
    for function in [
        "fun f() { $VC c.step(c.n) }",
        "fun f() { $C c.step(c.k) }",
        "fun f(inout c: C) { c.step(c.n) }",
    ] {
        let source = format!("{PRE}{}\n", function.replace("$VC", VAR_C).replace("$C", C));
        let error = project(&source, "f").err();
        assert_eq!(
            error.as_deref(),
            Some("general: copies a field of a root reserved by an inout receiver"),
            "{function}"
        );
    }
}

#[test]
fn a_field_copy_reads_without_moving_the_root() {
    for (function, expected) in [
        ("fun f() { $C ownt(c.n, c) }", None),
        ("fun f() { $C take(c.n); take(c.n) }", None),
        ("fun f(c: C) { take(c.n) }", None),
        ("fun f(inout c: C) { take(c.n) }", None),
        // 复制不与持有中的借用局部冲突。
        ("fun f() { $C borrow val x = c; take(c.n); look(x) }", None),
        (
            "fun f() { $C borrow val x = c.n; take(c.n); lookn(x) }",
            None,
        ),
        // L0131 `n`：根已交付。
        (
            "fun f() { $C takec(c, c.n) }",
            Some(("MOVE_UNAVAILABLE", 47)),
        ),
        (
            "fun f() { $C val d = c; take(c.n) }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
