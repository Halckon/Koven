//! 通用投影：闭包捕获 L1（闭包捕获提案 §3）。有捕获的普通 lambda 直接作 Borrow 实参时，每个捕获是
//! 本次调用的一个操作数：共享捕获为根上的 Shared 实参，mutating 捕获（体内直接赋值的本函数
//! Copyable 可变局部）为 Inout 实参，调用返回后不保留。move lambda 在形成处复制 Copyable 捕获、
//! 移出移动专属捕获，闭包值没有 loan。期望值与同一单元上的前端 `analyze_basic_unit_ownership`
//! 逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const PRE: &str = "class Res(val n: Int)\n\
class Box2(var a: Res, var n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun bump(inout r: Res): Unit {}\n\
fun pi(x: Int): Unit {}\n\
fun bumpi(inout x: Int): Unit {}\n\
fun run(f: () -> Unit): Unit { f() }\n\
fun runm(f: move () -> Unit): Unit { f() }\n\
fun keep(own f: () -> Unit): Unit {}\n\
fun keepm(own f: move () -> Unit): Unit {}\n\
fun apply(f: (Int) -> Unit, x: Int): Unit { f(x) }\n\
fun two(f: () -> Unit, g: () -> Unit): Unit { f(); g() }\n\
fun withr(f: () -> Unit, r: Res): Unit { f() }\n\
fun withe(f: () -> Unit, own r: Res): Unit { f() }\n\
fun withi(f: () -> Unit, inout r: Res): Unit { f() }\n";

const H: &str = "val h = Res(1);";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{}\n", function.replace("$H", H));
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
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
fn a_shared_capture_is_held_for_the_call() {
    judged(&[
        ("fun f() { $H run({ look(h) }); eat(h) }", None),
        ("fun f() { $H run { look(h) }; eat(h) }", None),
        ("fun f() { $H run({ look(h) }); run({ look(h) }) }", None),
        ("fun f() { $H withr({ look(h) }, h); eat(h) }", None),
        ("fun f() { $H withe({ look(h) }, Res(3)); eat(h) }", None),
        (
            "fun f() { $H for (i in 0..2) { run({ look(h) }) }; eat(h) }",
            None,
        ),
        ("fun f(inout r: Res) { run({ look(r) }) }", None),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ look(b.a) }) }",
            None,
        ),
        // L0135：同一调用中移出或独占捕获的根，主区间在后一个实参。
        (
            "fun f() { $H withe({ look(h) }, h) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        (
            "fun f() { var h = Res(1); withi({ look(h) }, &h) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        (
            "fun f(own r: Res) { withe({ look(r) }, r) }",
            Some(("LOAN_CONFLICT", 39)),
        ),
        // L0131：捕获已移出的值。
        (
            "fun f() { $H eat(h); run({ look(h) }) }",
            Some(("LOAN_UNAVAILABLE", 45)),
        ),
        (
            "fun f(c: Boolean) { $H if (c) { eat(h) }; run({ look(h) }) }",
            Some(("LOAN_UNAVAILABLE", 66)),
        ),
    ]);
}

#[test]
fn a_mutating_capture_is_exclusive_for_the_call() {
    judged(&[
        ("fun f() { var x = 0; run({ x = x + 1 }); pi(x) }", None),
        (
            "fun f() { var x = 0; run({ x = x + 1; x = x + 2 }); pi(x) }",
            None,
        ),
        (
            "fun f() { var x = 0; for (i in 0..2) { run({ x = x + i }) }; pi(x) }",
            None,
        ),
        ("fun f() { var x = 0; run({ pi(x) }); x = 2 }", None),
        // L0135 `x`：同一调用中再读或再写被独占捕获的局部。
        (
            "fun f() { var x = 0; apply({ v -> x = x + v }, x) }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        (
            "fun f() { var x = 0; two({ x = x + 1 }, { x = x + 2 }) }",
            Some(("LOAN_CONFLICT", 42)),
        ),
        (
            "fun f() { var x = 0; two({ x = x + 1 }, { pi(x) }) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
    ]);
}

#[test]
fn a_move_lambda_copies_or_moves_its_captures_when_formed() {
    judged(&[
        ("fun f(own r: Res) { keep(move { look(r) }) }", None),
        ("fun f(own r: Res): () -> Unit = move { look(r) }", None),
        ("fun f() { $H runm(move { look(h) }) }", None),
        (
            "fun f() { var n = 3; val a = move { pi(n) }; n = 4; a() }",
            None,
        ),
        // L0131：移入闭包之后再用源。
        (
            "fun f() { $H runm(move { look(h) }); look(h) }",
            Some(("LOAN_UNAVAILABLE", 55)),
        ),
        (
            "fun f() { $H keepm(move { look(h) }); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 55)),
        ),
        (
            "fun f() { $H for (i in 0..2) { runm(move { look(h) }) } }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
        // L0138：从 Borrow 形参移入闭包。
        (
            "fun f(r: Res) { val a = move { look(r) }; a() }",
            Some(("MOVE_BORROWED", 36)),
        ),
    ]);
}

#[test]
fn unproven_captures_stay_out_of_scope() {
    // 闭包局部（L2）、逃逸（L0137）、体内移出或独占使用捕获（L0133/L0134/L0135）、对 `inout` 形参
    // 或字段的 mutating 捕获（L0135）、捕获借用局部（L0164）与嵌套 lambda 报告范围外。
    for function in [
        "fun f() { $H val a = { look(h) }; a(); eat(h) }",
        "fun f() { $H keep({ look(h) }) }",
        "fun f() { $H run({ eat(h) }) }",
        "fun f() { $H run({ val q = h; look(q) }) }",
        "fun f() { var h = Res(1); run({ bump(&h) }) }",
        "fun f(inout x: Int) { run({ x = x + 1 }) }",
        "fun f() { var b = Box2(Res(1), 2); run({ b.n = 3 }) }",
        "fun f() { $H borrow val t = h; run({ look(t) }) }",
        "fun f() { $H run({ run({ look(h) }) }); eat(h) }",
        // 体内对 Copyable 捕获的独占借用（L0135）、给不可变局部赋值（L0134）、move 闭包捕获借用局部
        // （L0138/L0164）。
        "fun f() { var x = 0; run({ bumpi(&x) }) }",
        "fun f() { val x = 0; run({ x = 1 }) }",
        "fun f() { $H borrow val t = h; keep(move { look(t) }) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
