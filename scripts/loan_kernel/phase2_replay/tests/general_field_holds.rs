//! 通用投影：借用局部的字段级持有。借用局部的初值是跟踪槽的字段链时，宿主把链的第一级字段交给
//! 内核（内核的访问粒度是一级字段，`h.left.id` 与 `h.left` 和同样的访问重叠），派生借用沿用父借用的
//! 字段，借用调用的结果按来源实参的 place。持有期间只有重叠的排他访问冲突。期望值与固定前端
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

const PRE: &str = "class R(val id: Int)\n\
class H(var left: R, var right: R, var n: Int, val k: Int)\n\
value class P(var a: Int, var b: Int)\n\
class L(var xs: MutableList<Int>, var ys: MutableList<Int>, var n: Int)\n\
class G(var h: H, var m: Int)\n\
class Q(var rg: IntRange, var n: Int)\n\
fun bumpr(inout rg: IntRange) {}\n\
fun visit(inout target: R) {}\n\
fun look(r: R) {}\n\
fun lookh(h: H) {}\n\
fun bump(inout n: Int) {}\n\
fun bumpl(inout xs: MutableList<Int>) {}\n\
fun lookn(n: Int) {}\n\
fun take(own h: H) {}\n\
fun pick(h: H): borrow R from h = h.left\n\
fun pickr(r: R): borrow R from r = r\n";

const H: &str = "val h = H(R(1), R(2), 0, 1);";
const L: &str = "val l = L(mutableListOf<Int>(), mutableListOf<Int>(), 0);";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{}\n", function.replace("$H", H).replace("$L", L));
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
fn a_field_borrow_local_blocks_only_its_own_field() {
    for (function, expected) in [
        // 其他字段的独占借用与写入、整根的共享读取：前端接受。原先持有表按根记录，内核误拒。
        (
            "fun f() { $H borrow val x = h.left; visit(&h.right); look(x) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = h.left; bump(&h.n); look(x) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = h.left; h.n = 3; look(x) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = h.left; lookh(h); look(x) }",
            None,
        ),
        (
            "fun f(inout h: H) { borrow val x = h.left; visit(&h.right); look(x) }",
            None,
        ),
        (
            "fun f() { var p = P(1, 2); borrow val x = p.a; p.b = 3; lookn(x) }",
            None,
        ),
        // L0135：同一字段的独占借用与写入。
        (
            "fun f() { $H borrow val x = h.left; visit(&h.left); look(x) }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        (
            "fun f() { $H borrow val x = h.n; h.n = 3; lookn(x) }",
            Some(("LOAN_CONFLICT", 59)),
        ),
        // L0135：整根的移出与替换与字段持有重叠。
        (
            "fun f() { $H borrow val x = h.left; take(h); look(x) }",
            Some(("LOAN_CONFLICT", 67)),
        ),
        (
            "fun f() { var h = H(R(1), R(2), 0, 1); borrow val x = h.left; h = H(R(3), R(4), 0, 1); look(x) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        (
            "fun f(inout h: H) { borrow val x = h.left; h = H(R(1), R(2), 0, 1); look(x) }",
            Some(("LOAN_CONFLICT", 43)),
        ),
        (
            "fun f() { var p = P(1, 2); borrow val x = p.a; p = P(3, 4); lookn(x) }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        // L0134：可写性先于借用冲突。
        (
            "fun f() { $H borrow val x = h.left; h.k = 3; look(x) }",
            Some(("LOAN_IMMUTABLE", 62)),
        ),
        (
            "fun f(h: H) { borrow val x = h.left; visit(&h.right); look(x) }",
            Some(("LOAN_IMMUTABLE", 43)),
        ),
        // L0135 `&`（else 臂）：then 臂借另一个字段，前端接受。原先内核在 then 臂报告。
        (
            "fun f(c: Boolean) { $H borrow val x = h.left; if (c) { visit(&h.right) } else { visit(&h.left) }; look(x) }",
            Some(("LOAN_CONFLICT", 112)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn deeper_chains_and_derived_borrows_hold_the_first_level_field() {
    for (function, expected) in [
        (
            "fun f() { $H borrow val x = h.left.id; visit(&h.right); lookn(x) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = h.left; borrow val y = x; visit(&h.right); look(y) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = h.left; borrow val y = x.id; visit(&h.right); lookn(y) }",
            None,
        ),
        (
            "fun f() { val g = G(H(R(1), R(2), 0, 1), 0); borrow val x = g.h.left; g.m = 2; look(x) }",
            None,
        ),
        // L0135 `&`。
        (
            "fun f() { $H borrow val x = h.left.id; visit(&h.left); lookn(x) }",
            Some(("LOAN_CONFLICT", 71)),
        ),
        (
            "fun f() { $H borrow val x = h.left; borrow val y = x.id; visit(&h.left); lookn(y) }",
            Some(("LOAN_CONFLICT", 89)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn borrow_call_results_hold_their_source_place() {
    for (function, expected) in [
        // 前端接受：`pickr(h.left)` 的结果只借 `h.left`。
        (
            "fun f() { $H borrow val x = pickr(h.left); visit(&h.right); look(x) }",
            None,
        ),
        (
            "fun f() { $H borrow val x = pickr(h.left); h.n = 3; look(x) }",
            None,
        ),
        // L0135 `&`：同一字段；`pick(h)` 的来源与整根借用局部按整根持有。
        (
            "fun f() { $H borrow val x = pickr(h.left); visit(&h.left); look(x) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        (
            "fun f() { $H borrow val x = pick(h); visit(&h.right); look(x) }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        (
            "fun f() { $H borrow val x = h; visit(&h.right); lookh(x) }",
            Some(("LOAN_CONFLICT", 63)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_loop_over_a_field_holds_that_field() {
    for (function, expected) in [
        ("fun f() { $L for (x in l.xs) { l.n = x } }", None),
        // Copyable 来源（`IntRange` 字段）是复制，前端不持有借用：按来源表达式的类型判定，不按根。
        (
            "fun f() { val q = Q(0..1, 0); for (i in q.rg) { q.rg = 0..2 } }",
            None,
        ),
        (
            "fun f() { val q = Q(0..1, 0); for (i in q.rg) { bumpr(&q.rg) } }",
            None,
        ),
        ("fun f() { $L for (x in l.xs) { bumpl(&l.ys) } }", None),
        // L0135 `&`。
        (
            "fun f() { $L for (x in l.xs) { bumpl(&l.xs) } }",
            Some(("LOAN_CONFLICT", 92)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
