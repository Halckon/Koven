//! 通用投影：两阶段 receiver（Guide 10 Two-Phase Borrows）。方法调用（用户方法与内建操作）的 Inout
//! receiver 在实参求值期间是 Reserved：实参中对其根的只读访问（读取、复制、已完成的嵌套调用的共享借用）
//! 前端接受；激活时与仍存活的实参借用（交给被调的 Borrow、Inout 实参）重叠报 L0135。宿主为调用发出
//! 两阶段标记，实参中对 receiver 根的嵌套访问只投影只读的；移出、独占借用与分支报告范围外。期望值与
//! 固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为
//! 双方接受。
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
class H(var left: R, var right: R, var n: Int) {\n\
    inout fun step(own k: Int) {}\n\
    inout fun stepb(k: Int) {}\n\
    inout fun stepr(r: R) {}\n\
    inout fun step2(inout r: R, own k: Int) {}\n\
    fun size(): Int = 0\n\
}\n\
class K(var n: Int) {\n\
    inout fun stepk(k: K) {}\n\
}\n\
fun mk(): H = H(R(1), R(2), 0)\n\
fun mkk(): K = K(1)\n\
fun look(r: R) {}\n\
fun lookh(h: H): Int = 0\n\
fun take(own h: H): Int = 0\n\
fun bump(inout h: H): Int = 0\n\
fun idn(own n: Int): Int = n\n\
fun two(own a: Int, inout r: R): Int = 0\n\
fun lookl(xs: MutableList<Int>) {}\n\
fun addl(inout xs: MutableList<Int>): Int = 0\n\
fun lenl(xs: MutableList<Int>): Int = 0\n\
fun eatl(own xs: MutableList<Int>): Int = 0\n\
class L(var xs: MutableList<Int>, var n: Int)\n";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn reads_of_a_reserved_receiver_root_are_admitted() {
    for function in [
        "fun f() { var h = mk(); h.step(lookh(h)) }",
        "fun f() { var h = mk(); h.step(h.size()) }",
        "fun f() { var h = mk(); h.step(h.n) }",
        "fun f() { var h = mk(); h.step(lookh(h) + h.n) }",
        "fun f() { var h = mk(); h.step(idn(h.n)) }",
        "fun f() { var h = mk(); var g = mk(); h.step(two(h.n, &g.left)) }",
        "fun f(inout h: H) { h.step(lookh(h)) }",
        "fun f(own h: H) { h.step(h.n) }",
        // K3：不可变 handle 的 Inout receiver。
        "fun f() { val h = mk(); h.step(h.n) }",
        "fun f() { val h = mk(); h.step(lookh(h)) }",
        "fun f() { var h = mk(); for (i in 0..3) { h.step(lookh(h)) } }",
        "fun f() { var h = mk(); h.step(lookh(h)); take(h) }",
        // 内建容器 receiver：Guide 10 的 `list.add(list.size)`。
        "fun f() { var xs = mutableListOf<Int>(); xs.add(xs.size) }",
        "fun f() { var xs = mutableListOf<Int>(); xs.add(xs[0]) }",
        "fun f() { var xs = mutableListOf<Int>(); xs.add(lenl(xs)) }",
    ] {
        assert_eq!(projected(function), Ok(None), "{function}");
    }
}

#[test]
fn an_activated_receiver_conflicts_with_live_argument_loans() {
    for (function, expected) in [
        // L0135：交给被调的 Borrow 实参与 receiver 重叠（前端标在实参起点，内核标在字段名，K1 已知差异）。
        (
            "fun f() { var h = mk(); h.stepb(h.n) }",
            ("LOAN_CONFLICT", 34),
        ),
        (
            "fun f() { var h = mk(); h.stepr(h.left) }",
            ("LOAN_CONFLICT", 34),
        ),
        (
            "fun f() { var k = mkk(); k.stepk(k) }",
            ("LOAN_CONFLICT", 33),
        ),
        // L0135 `h`/`xs`：持有中的借用局部与 receiver 的独占访问冲突。
        (
            "fun f() { var h = mk(); borrow val x = h.left; h.step(h.n); look(x) }",
            ("LOAN_CONFLICT", 47),
        ),
        (
            "fun f() { var xs = mutableListOf<Int>(); borrow val v = xs; xs.add(xs.size); lookl(v) }",
            ("LOAN_CONFLICT", 60),
        ),
        // L0134、L0131：receiver 仍须可写、可用。
        ("fun f(h: H) { h.step(h.n) }", ("LOAN_IMMUTABLE", 14)),
        (
            "fun f() { val xs = mutableListOf<Int>(); xs.add(xs.size) }",
            ("LOAN_IMMUTABLE", 41),
        ),
        (
            "fun f() { var h = mk(); take(h); h.step(1) }",
            ("LOAN_UNAVAILABLE", 33),
        ),
    ] {
        assert_eq!(projected(function), Ok(Some(expected)), "{function}");
    }
}

#[test]
fn writes_and_moves_of_a_reserved_receiver_root_stay_out_of_scope() {
    // 前端在嵌套处报 L0135；宿主先发出嵌套操作，内核会在 receiver 处报不可用，主区间不同。分支操作数
    // 与字段 receiver 同样报告范围外。
    for function in [
        "fun f() { var h = mk(); h.step(take(h)) }",
        "fun f() { var h = mk(); h.step(bump(&h)) }",
        "fun f() { var h = mk(); h.step(two(h.n, &h.left)) }",
        "fun f() { var xs = mutableListOf<Int>(); xs.add(addl(&xs)) }",
        "fun f() { var xs = mutableListOf<Int>(); xs.add(eatl(xs)) }",
        "fun f() { var h = mk(); h.step(if (lookh(h) > 0) { 1 } else { 2 }) }",
        "fun f() { var l = L(mutableListOf<Int>(), 0); l.xs.add(l.xs.size) }",
        // 普通实参位置的 Inout 不推迟激活：之后读取其根前端 L0135 `g`。
        "fun f() { var h = mk(); var g = mk(); h.step2(&g.left, lookh(g)) }",
        // 索引赋值不是方法调用，不适用两阶段（前端接受）。
        "fun f() { var m = mutableMapOf<Int, Int>(); m[1] = m.size }",
    ] {
        let error = projected(function).expect_err(function);
        assert!(
            error.contains("operand touches a root reserved by the same call"),
            "{function}: {error}"
        );
    }
}
