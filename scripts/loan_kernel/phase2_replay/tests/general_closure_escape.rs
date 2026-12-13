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
fun runk(g: () -> Unit) {}\n";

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
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
