//! 闭包逃逸（剩余分组 7）。Guide 07：有捕获的普通 lambda 是 borrowed closure，捕获它的 move
//! closure 同样携带借用；它们不得 return 或交给 Value 形参（L0137），可绑定、移交与作 Borrow 实参。
//! 宿主在逃逸位置发出 `Op::Escape`：闭包局部取其槽，立即 lambda 新建临时槽承载。期望值逐例经前端
//! 核对，注释为前端诊断，偏移从 `fun f` 起算。
// 部分用例没有其他跟踪槽，不读取 `tracked`。
#[allow(dead_code)]
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class R(val n: Int)\n\
class C(var g: () -> Int)\n\
fun eat(own r: R) {}\n\
fun keepf(own g: () -> Int) {}\n\
fun runf(g: () -> Int): Int = g()\n\
fun keepi(own g: (Int) -> Int) {}\n\
fun runk(g: () -> Unit) {}\n\
fun two(own g: () -> Int, n: Int) {}\n\
fun keepr(r: R): borrow R from r = r\n\
fun runfi(g: (Int) -> () -> Int) {}\n\
fun keepff(own g: () -> () -> Int) {}\n\
fun runfq(g: () -> () -> Int) {}\n";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    match project(&source, "f")?.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn borrowed_closures_do_not_escape() {
    for (function, expected) in [
        // L0137：立即 lambda 作表达式体或 Value 实参，区间是整个 lambda。
        ("fun f(n: Int): () -> Int = { n }", 27),
        ("fun f(n: Int) { keepf({ n }) }", 22),
        ("fun f(n: Int): () -> Int = (({ n }))", 29),
        // 括号：Value 实参标在含括号的整个实参，return 标在去括号后的值。
        ("fun f(n: Int) { keepf(({ n })) }", 22),
        ("fun f(n: Int) { keepf((((({ n }))))) }", 22),
        // 有捕获的 lambda 以借用闭包为结果：外层自身在形成处先报告。
        ("fun f(n: Int): () -> () -> Int = { ({ n }) }", 33),
        ("fun f(n: Int) { keepff({ ({ n }) }) }", 23),
        ("fun f(n: Int): () -> Int { val g = { n }; return (g) }", 50),
        (
            "fun f(n: Int): () -> Int { val g = { n }; return ((g)) }",
            51,
        ),
        // 循环内每轮形成一个新闭包（for 绑定是捕获）。
        (
            "fun f(xs: List<Int>) { for (x in xs) { keepf({ x }) } }",
            45,
        ),
        // L0137：闭包局部（含移交后的局部、条件路径）return 或交给 Value 形参。
        ("fun f(n: Int): () -> Int { val g = { n }; return g }", 49),
        ("fun f(n: Int) { val g = { n }; keepf(g) }", 37),
        // 名称的逃逸标在含括号的整个实参上（"(g)"）。
        ("fun f(n: Int) { val g = { n }; keepf((g)) }", 37),
        (
            "fun f(n: Int, c: Boolean) { val g = { n }; if (c) { keepf(g) } }",
            58,
        ),
        ("fun f(n: Int) { val g = { n }; val h = g; keepf(h) }", 48),
        ("fun f(n: Int) { val g = { n }; runf(g); keepf(g) }", 46),
        ("fun f(n: Int) { val g = { n }; keepf(g); keepf(g) }", 37),
        // L0137：捕获借用闭包的 move closure 同样携带借用。
        (
            "fun f(n: Int): () -> Int { val g = { n }; return move { g() } }",
            49,
        ),
        ("fun f(n: Int) { val g = { n }; keepf(move { g() }) }", 37),
    ] {
        assert_eq!(
            projected(function),
            Ok(Some(("CLOSURE_ESCAPE", expected))),
            "{function}"
        );
    }
}

#[test]
fn closures_capturing_tracked_values_do_not_escape() {
    for (function, expected) in [
        // L0137：闭包局部只表现为对捕获根的借用，逃逸位置先使用借用再检查。
        (
            "fun f(own r: R) { val g = { r.n }; keepf(g) }",
            ("CLOSURE_ESCAPE", 41),
        ),
        (
            "fun f(own r: R): () -> Int { val g = { r.n }; return g }",
            ("CLOSURE_ESCAPE", 53),
        ),
        (
            "fun f(own r: R) { val g = { r.n }; keepf((g)) }",
            ("CLOSURE_ESCAPE", 41),
        ),
        (
            "fun f(own r: R) { val g = { r.n }; keepf(g); keepf(g) }",
            ("CLOSURE_ESCAPE", 41),
        ),
        (
            "fun f(own r: R, c: Boolean) { val g = { r.n }; if (c) { keepf(g) } }",
            ("CLOSURE_ESCAPE", 62),
        ),
        (
            "fun f(own r: R) { val g = { r.n }; runf(g); keepf(g) }",
            ("CLOSURE_ESCAPE", 50),
        ),
        (
            "fun f(own r: R) { val g = { r.n }; two(g, 1) }",
            ("CLOSURE_ESCAPE", 39),
        ),
        (
            "fun f(own r: R, own s: R) { val g = { r.n + s.n }; keepf(g) }",
            ("CLOSURE_ESCAPE", 57),
        ),
        (
            "fun f(own r: R) { var x = 0; val g = { x = r.n; 1 }; keepf(g) }",
            ("CLOSURE_ESCAPE", 59),
        ),
        // L0135 `r` 先于逃逸：持有期间移出捕获根。
        (
            "fun f(own r: R) { val g = { r.n }; eat(r); keepf(g) }",
            ("LOAN_CONFLICT", 39),
        ),
        // L0137：立即 lambda 在形成处报告，先于捕获读取与体内诊断（L0131、L0133、L0164）。
        ("fun f(own r: R) { keepf({ r.n }) }", ("CLOSURE_ESCAPE", 24)),
        (
            "fun f(own r: R): () -> Int = { r.n }",
            ("CLOSURE_ESCAPE", 29),
        ),
        (
            "fun f(own r: R) { eat(r); keepf({ r.n }) }",
            ("CLOSURE_ESCAPE", 32),
        ),
        (
            "fun f(n: Int) { var x = 0; keepf({ x = n; 1 }) }",
            ("CLOSURE_ESCAPE", 33),
        ),
        (
            "fun f(own r: R) { borrow val b = keepr(r); keepf({ b.n }) }",
            ("CLOSURE_ESCAPE", 49),
        ),
        (
            "fun f(own r: R) { keepf({ eat(r); 1 }) }",
            ("CLOSURE_ESCAPE", 24),
        ),
        (
            "fun f(own r: R, own s: R) { eat(s); two({ r.n }, 1); eat(s) }",
            ("CLOSURE_ESCAPE", 40),
        ),
    ] {
        assert_eq!(projected(function), Ok(Some(expected)), "{function}");
    }
    // 前端接受：闭包局部只作 Borrow 实参，结束后移出捕获根。
    for function in [
        "fun f(own r: R) { val g = { r.n }; runf(g); eat(r) }",
        "fun f(own r: R) { runf({ r.n }); keepf({ 1 }) }",
    ] {
        assert_eq!(projected(function), Ok(None), "{function}");
    }
}

#[test]
fn escapes_follow_the_flow_order() {
    for (function, expected) in [
        // 逃逸之前的诊断先报（L0131 `r`），逃逸先于之后的诊断（L0137）。
        (
            "fun f(own r: R, n: Int) { eat(r); eat(r); keepf({ n }) }",
            ("MOVE_UNAVAILABLE", 38),
        ),
        (
            "fun f(own r: R, n: Int) { keepf({ n }); eat(r); eat(r) }",
            ("CLOSURE_ESCAPE", 32),
        ),
        (
            "fun f(own r: R, n: Int) { val g = { n }; eat(r); eat(r); keepf(g) }",
            ("MOVE_UNAVAILABLE", 53),
        ),
        (
            "fun f(own r: R, n: Int) { val g = { n }; keepf(g); eat(r); eat(r) }",
            ("CLOSURE_ESCAPE", 47),
        ),
    ] {
        assert_eq!(projected(function), Ok(Some(expected)), "{function}");
    }
}

#[test]
fn closures_without_borrows_may_escape() {
    // 前端接受：move closure 只捕获复制快照、无捕获 lambda、Borrow 实参、不逃逸的 move closure、
    // 不可达的逃逸。
    for function in [
        "fun f(n: Int): () -> Int = move { n }",
        "fun f(n: Int) { keepf(move { n }) }",
        "fun f(): () -> Int = { 1 }",
        "fun f(n: Int) { runf({ n }) }",
        "fun f(n: Int) { val g = { n }; val h = move { g() } }",
        "fun f(n: Int) { return; keepf({ n }) }",
        // move closure 体内的普通 lambda 借的是它自己的快照。
        "fun f(n: Int): () -> Int = move { runf({ n }) }",
        // lambda 内声明的局部与 lambda 形参不是捕获。
        "fun f() { keepf({ val k = 1; k }) }",
        "fun f() { keepi({ x -> x }) }",
    ] {
        assert_eq!(projected(function), Ok(None), "{function}");
    }
}

#[test]
fn a_captured_borrowed_closure_delivered_inside_a_lambda_is_a_borrowed_move() {
    // 前端 L0133 @44 "g" 先于 L0137：lambda 体内的捕获只是共享绑定，按值交出即移出借用。
    assert_eq!(
        projected("fun f(n: Int) { val g = { n }; runk({ keepf(g) }) }"),
        Ok(Some(("MOVE_BORROWED", 44)))
    );
}

#[test]
fn immediately_consumed_closures_inside_a_returned_value_are_not_escapes() {
    // 返回调用的结果，lambda 只是该调用的 Borrow 实参（标准库 `copyByteArray` 的形状，前端接受）。
    assert_eq!(projected("fun f(n: Int): Int = runf({ n })"), Ok(None));
}

#[test]
fn other_escape_shapes_stay_out_of_scope() {
    for function in [
        // 控制表达式交出闭包值（前端 L0137 在各臂的 `g`）。
        "fun f(n: Int, c: Boolean): () -> Int { val g = { n }; return if (c) g else g }",
        // 写入字段（前端 L0137）。
        "fun f(n: Int, own c: C) { c.g = { n } }",
        // 可重新赋值的闭包局部，以及把借用闭包赋给局部（前端 L0137 在之后交出的 `x`）。
        "fun f(n: Int) { var g = { n }; keepf(g) }",
        "fun f(n: Int) { val g = { n }; var x: () -> Int = { 1 }; x = g; keepf(x) }",
        // 控制表达式初始化的局部（前端 L0137 在之后交出的 `k`）。
        "fun f(n: Int, c: Boolean) { val g = { n }; val h = { 1 }; val k = if (c) g else h; keepf(k) }",
        "fun f(n: Int, c: Boolean) { val k = if (c) ({ n }) else ({ 1 }); keepf(k) }",
        "fun f(n: Int, c: Boolean) { val g = { n }; var x: () -> Int = { 1 }; x = if (c) g else g; keepf(x) }",
        "fun f(n: Int, c: Boolean): () -> Int { val g = { n }; val h = { 1 }; val k = if (c) g else h; return k }",
        // 无捕获的 lambda 以借用闭包为结果（前端 L0137 在体内的结果）。
        "fun f(): (Int) -> () -> Int = { x -> ({ x }) }",
        "fun f() { runfi({ x -> ({ x + 1 }) }) }",
        "fun f() { val h: (Int) -> () -> Int = { x -> val k = ({ x }); k } }",
        // 有捕获、但不在逃逸位置的 lambda 以借用闭包为结果（前端 L0137 在体内的结果）。
        "fun f(n: Int) { runfi({ x -> ({ n }) }) }",
        "fun f(n: Int) { runfq({ ({ n }) }) }",
        "fun f(n: Int) { runfq({ val g = { n }; g }) }",
        "fun f(n: Int) { val x = { ({ n }) } }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
