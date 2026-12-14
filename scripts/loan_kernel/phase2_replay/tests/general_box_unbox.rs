//! 内建 `Box<T>` 的消费拆箱 `box.unbox()`（剩余分组 5）。Guide 11：`unbox()` 消费 `Box<T>` 并把载荷
//! 所有权交给调用方，其后使用原 `box` 按普通 move 规则报 L0131。按前端的 `box_unbox_receiver` 事实
//! 投影为 receiver 按值的一次调用。期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "value class V(val n: Int)\n\
value class W(val r: Inner)\n\
class Inner(val n: Int)\n\
fun eatb(own b: Box<V>): Unit {}\n\
fun lookb(b: Box<V>): Unit {}\n\
fun eatw(own w: W): Unit {}\n";

/// 内核拒绝时返回码与相对 `fun f` 的偏移；投影报告范围外时返回 Err。
fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn unbox_consumes_the_box() {
    for (function, expected) in [
        ("fun f() { val b = Box(V(7)); val v = b.unbox() }", None),
        ("fun f() { val b = Box(V(7)); val v = (b).unbox() }", None),
        ("fun f(own b: Box<V>) { val v = b.unbox() }", None),
        // 前端 L0131 `b`：拆箱之后再拆箱或借用、移交之后拆箱、条件拆箱之后借用、循环中拆箱。
        (
            "fun f() { val b = Box(V(7)); val v = b.unbox(); val w = b.unbox() }",
            Some(("MOVE_UNAVAILABLE", 56)),
        ),
        (
            "fun f() { val b = Box(V(7)); val v = b.unbox(); lookb(b) }",
            Some(("LOAN_UNAVAILABLE", 54)),
        ),
        (
            "fun f() { val b = Box(V(7)); eatb(b); val v = b.unbox() }",
            Some(("MOVE_UNAVAILABLE", 46)),
        ),
        (
            "fun f(c: Boolean) { val b = Box(V(7)); if (c) { val v = b.unbox() }; lookb(b) }",
            Some(("LOAN_UNAVAILABLE", 75)),
        ),
        (
            "fun f() { val b = Box(V(7)); val n = b.unbox().n; lookb(b) }",
            Some(("LOAN_UNAVAILABLE", 56)),
        ),
        (
            "fun f(c: Boolean) { var b = Box(V(7)); while (c) { val v = b.unbox() } }",
            Some(("MOVE_UNAVAILABLE", 59)),
        ),
        // 前端 L0133：Borrow 形参不能被消费。
        (
            "fun f(b: Box<V>) { val v = b.unbox() }",
            Some(("MOVE_BORROWED", 27)),
        ),
        // 载荷所有权交给结果：移动专属载荷照常跟踪（前端 L0131 `w`）。
        (
            "fun f() { val b = Box(W(Inner(1))); val w = b.unbox(); eatw(w); eatw(w) }",
            Some(("MOVE_UNAVAILABLE", 69)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
