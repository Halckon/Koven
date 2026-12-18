//! 通用投影：carrier 结果的调用点（Guide 12 N1a，调用结果提案 §3 C）。标准库 `take`/`drop` 交付的
//! `View<T> from source` 延续来源的根 loan：显式 `borrow val`、`for` source 与立即的 Borrow 实参按
//! 来源实参（或 receiver）的根与一级字段投影，与借用调用的借用局部、字段来源的 `for` 相同。carrier
//! 生产者只能来自受信标准源码，因此在带标准源码的单元中分析（`host::standard`）。期望值与同一单元上
//! 的前端 `analyze_basic_unit_ownership` 逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为
//! 双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project_with_standard;
use lang_frontend_kernel::Failure;

const PRE: &str = "import koven.algorithms.take\n\
import koven.algorithms.drop\n\
fun read(view: View<String>): Unit {}\n\
fun eat(own xs: List<String>): Unit {}\n\
fun look(xs: List<String>): Unit {}\n\
class H(var xs: List<String>, var ys: List<String>)\n\
fun mkh(): H = H(listOf(\"a\"), listOf(\"b\"))\n\
fun eath(own h: H): Unit {}\n\
fun cnt(xs: List<String>): Int = 0\n\
class G(var xs: List<String>, var n: Int)\n\
fun mkg(): G = G(listOf(\"a\"), 0)\n\
fun readbi(view: View<String>, inout k: Int): Unit {}\n\
fun readeat(view: View<String>, own xs: List<String>): Unit {}\n\
fun readgx(view: View<String>, own g: G): Unit {}\n";

const XS: &str = "val xs = listOf(\"a\", \"b\");";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{}\n", function.replace("$X", XS));
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project_with_standard(&source, "case.ko", "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

fn judged(cases: &[(&str, Option<(&'static str, usize)>)]) {
    for (function, expected) in cases {
        assert_eq!(projected(function), Ok(*expected), "{function}");
    }
}

#[test]
fn a_carrier_borrow_local_holds_its_source_root() {
    judged(&[
        ("fun f() { $X borrow val v = take(xs, 2); read(v) }", None),
        (
            "fun f() { $X borrow val v = take(xs, 2); read(v); eat(xs) }",
            None,
        ),
        (
            "fun f() { $X borrow val v = take(xs, 2); look(xs); read(v) }",
            None,
        ),
        ("fun f() { $X borrow val v = xs.take(2); read(v) }", None),
        // L0135 `xs`：View 存活期间移出来源根。
        (
            "fun f() { $X borrow val v = take(xs, 2); eat(xs); read(v) }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        (
            "fun f() { $X borrow val v = xs.take(2); eat(xs); read(v) }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        (
            "fun f(c: Boolean) { $X borrow val v = take(xs, 2); if (c) { eat(xs) }; read(v) }",
            Some(("LOAN_CONFLICT", 88)),
        ),
        // 实参中读取来源根不影响之后的持有：L0135 `xs`。
        (
            "fun f() { val xs = listOf(\"a\"); borrow val v = take(xs, cnt(xs)); eat(xs); read(v) }",
            Some(("LOAN_CONFLICT", 70)),
        ),
        // 派生 View 继承父借用的根。L0135 `xs`。
        (
            "fun f() { $X borrow val v = take(xs, 2); borrow val w = take(v, 1); read(w) }",
            None,
        ),
        (
            "fun f() { $X borrow val v = take(xs, 2); borrow val w = take(v, 1); eat(xs); read(w) }",
            Some(("LOAN_CONFLICT", 96)),
        ),
        (
            "fun f() { $X borrow val v = take(xs, 2); borrow val w = v.drop(1); read(w); eat(xs) }",
            None,
        ),
        // 一级字段来源：读取其他字段与整根前端接受；View 存活期间整根移出 L0135 `h`。（移动专属
        // 字段的写入尚未建模，见字段级 place 提案 §6。）
        (
            "fun f() { val h = mkh(); borrow val v = take(h.xs, 1); look(h.ys); read(v) }",
            None,
        ),
        (
            "fun f() { val h = mkh(); borrow val v = take(h.xs, 1); eath(h); read(v) }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        (
            "fun f() { val h = mkh(); borrow val v = take(h.xs, 1); read(v); eath(h) }",
            None,
        ),
        (
            "fun f() { val g = mkg(); borrow val v = take(g.xs, 1); g.n = 3; read(v) }",
            None,
        ),
        // L0135 `xs`：Own 形参根同样受保护。
        (
            "fun f(own xs: List<String>) { borrow val v = take(xs, 2); eat(xs); read(v) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // Guide v0.94 R-loop（SPEC-1021）：循环体内的 carrier 局部每轮建立、本轮结束。
        (
            "fun f() { $X for (i in 0..2) { borrow val v = take(xs, 1); read(v) } }",
            None,
        ),
        (
            "fun f() { $X for (i in 0..2) { borrow val v = take(xs, 1); read(v) }; eat(xs) }",
            None,
        ),
        // L0135 "xs" @87
        (
            "fun f() { $X for (i in 0..2) { borrow val v = take(xs, 1); eat(xs); read(v) } }",
            Some(("LOAN_CONFLICT", 87)),
        ),
    ]);
}

#[test]
fn a_carrier_loop_source_holds_its_root_for_the_whole_loop() {
    judged(&[
        ("fun f() { $X for (s in take(xs, 2)) { println(s) } }", None),
        ("fun f() { $X for (s in take(xs, 2)) { look(xs) } }", None),
        (
            "fun f() { $X for (s in take(xs, 2)) { println(s) }; eat(xs) }",
            None,
        ),
        ("fun f() { $X for (s in xs.take(2)) { println(s) } }", None),
        // `break`、`return` 结束隐藏借用。
        (
            "fun f() { $X for (s in take(xs, 2)) { break }; eat(xs) }",
            None,
        ),
        (
            "fun f() { $X for (s in take(xs, 2)) { return }; eat(xs) }",
            None,
        ),
        // L0135 `xs`/`h`：循环体内移出来源根。
        (
            "fun f() { $X for (s in xs.take(2)) { eat(xs) } }",
            Some(("LOAN_CONFLICT", 65)),
        ),
        (
            "fun f() { val h = mkh(); for (s in take(h.xs, 1)) { eath(h) } }",
            Some(("LOAN_CONFLICT", 57)),
        ),
        // 字段来源按一级字段持有：循环体写其他（Copyable）字段前端接受。
        (
            "fun f() { val g = mkg(); for (s in take(g.xs, 1)) { g.n = 3 } }",
            None,
        ),
        (
            "fun f() { var g = mkg(); for (s in g.xs.take(1)) { g.n = 3 } }",
            None,
        ),
        // 来源是借用局部 View 时沿用其持有，L0135 `xs`。
        (
            "fun f() { $X borrow val v = take(xs, 2); for (s in v.drop(0)) { eat(xs) } }",
            Some(("LOAN_CONFLICT", 92)),
        ),
    ]);
}

#[test]
fn a_carrier_borrow_argument_is_used_immediately() {
    judged(&[
        ("fun f() { $X read(take(xs, 2)) }", None),
        ("fun f() { $X read(take(xs, 2)); eat(xs) }", None),
        ("fun f() { $X read(xs.take(1)); eat(xs) }", None),
        (
            "fun f() { val h = mkh(); read(take(h.xs, 1)); eath(h) }",
            None,
        ),
        // 外层调用按来源的一级字段保留：同一调用中独占另一字段前端接受。
        (
            "fun f() { var g = mkg(); readbi(take(g.xs, 1), &g.n) }",
            None,
        ),
        (
            "fun f() { var g = mkg(); readbi(g.xs.take(1), &g.n) }",
            None,
        ),
        // L0135：同一调用中移出来源根。
        (
            "fun f() { val xs = listOf(\"a\"); readeat(take(xs, 1), xs) }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f() { val xs = listOf(\"a\"); readeat(xs.take(1), xs) }",
            Some(("LOAN_CONFLICT", 52)),
        ),
        (
            "fun f() { var g = mkg(); readgx(take(g.xs, 1), g) }",
            Some(("LOAN_CONFLICT", 47)),
        ),
    ]);
}

#[test]
fn nested_carriers_and_rejected_positions_stay_out_of_scope() {
    // 嵌套 carrier 的来源不是名称或字段链（前端按最内层来源的根判定）；条件初值与成员读取前端报
    // L0164，宿主不复制这些准入规则。
    for function in [
        "fun f() { $X borrow val v = take(take(xs, 2), 1); eat(xs); read(v) }",
        "fun f() { $X for (s in take(take(xs, 2), 1)) { eat(xs) } }",
        "fun f() { $X for (s in xs.take(2).drop(1)) { eat(xs) } }",
        "fun f(c: Boolean) { $X borrow val v = if (c) take(xs, 1) else take(xs, 2); read(v) }",
        "fun f() { $X val k = take(xs, 1).size; eat(xs) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
