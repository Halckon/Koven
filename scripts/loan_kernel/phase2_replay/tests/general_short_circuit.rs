//! 通用投影：`&&`、`||` 的右操作数只在部分路径上求值，投影为条件分支后由内核合流。
//! 期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断（码、主区间文本）；
//! 偏移从 `fun f` 起算，None 为双方接受。L0131 对应内核 `MOVE_UNAVAILABLE`/`LOAN_UNAVAILABLE`，
//! L0135 对应 `LOAN_CONFLICT`。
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
class H(val r: R, val l: List<R>)\n\
fun take(own r: R) {}\n\
fun takeb(own r: R): Boolean = true\n\
fun takeh(own h: H): Boolean = true\n\
fun takel(own l: List<R>): Boolean = true\n\
fun look(r: R): Boolean = true\n\
fun lookn(r: R?): Boolean = true\n\
fun lookh(h: H): Boolean = true\n\
fun poke(inout r: R): Boolean = true\n\
fun two(own a: R, b: Boolean) {}\n\
fun view(h: H): borrow R from h = h.r\n";

/// 首个拒绝的码与相对 `fun f` 的偏移；范围外时 panic。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    // 每例都有被跟踪的 owned 值，判定来自内核而非“无槽即接受”。
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn a_move_in_the_right_operand_happens_on_some_paths_only() {
    // 右操作数中的移动在汇合后是“可能已移动”：之后的使用被拒绝，不使用则接受。若投影丢掉右操作数，
    // 拒绝例会被静默接受；若无条件求值，结论在这些例子上相同，差别只在路径敏感的写法。
    for (function, expected) in [
        (
            "fun f(own h: R, c: Boolean) { if (c && takeb(h)) { } }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { val b = c && takeb(h) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { val b = look(h) && takeb(h) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { if (c && look(h)) { take(h) } }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean): Boolean { return c && takeb(h) }",
            None,
        ),
        ("fun f(own h: R, c: Boolean): Boolean = c && takeb(h)", None),
        // L0131 "h" @59
        (
            "fun f(own h: R, c: Boolean) { if (c && takeb(h)) { }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 59)),
        ),
        // L0131 "h" @59
        (
            "fun f(own h: R, c: Boolean) { if (c || takeb(h)) { }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 59)),
        ),
        // L0131 "h" @56：前端不按条件真假细分路径，then 分支同样是汇合后的状态。
        (
            "fun f(own h: R, c: Boolean) { if (c && takeb(h)) { take(h) } }",
            Some(("MOVE_UNAVAILABLE", 56)),
        ),
        // L0131 "h" @65
        (
            "fun f(own h: R, c: Boolean) { if (c && takeb(h)) { } else { take(h) } }",
            Some(("MOVE_UNAVAILABLE", 65)),
        ),
        // L0131 "h" @58
        (
            "fun f(own h: R, c: Boolean) { val b = c && takeb(h); take(h) }",
            Some(("MOVE_UNAVAILABLE", 58)),
        ),
        // L0131 "h" @59
        (
            "fun f(own h: R, c: Boolean) { if (!(c && takeb(h))) { take(h) } }",
            Some(("MOVE_UNAVAILABLE", 59)),
        ),
        // L0131 "h" @63
        (
            "fun f(own h: R, c: Boolean) { val s = \"${c && takeb(h)}\"; take(h) }",
            Some(("MOVE_UNAVAILABLE", 63)),
        ),
        // L0131 "h" @55：左操作数无条件求值。
        (
            "fun f(own h: R, c: Boolean) { val b = takeb(h) && look(h) }",
            Some(("LOAN_UNAVAILABLE", 55)),
        ),
        // L0131 "h" @53
        (
            "fun f(own h: R, c: Boolean) { take(h); if (c && look(h)) { } }",
            Some(("LOAN_UNAVAILABLE", 53)),
        ),
        // L0131 "h" @56：链中后续操作数位于前一个右操作数的汇合之后。
        (
            "fun f(own h: R, c: Boolean) { if (c && takeb(h) && look(h)) { } }",
            Some(("LOAN_UNAVAILABLE", 56)),
        ),
        // L0131 "h" @58
        (
            "fun f(own h: R, c: Boolean) { if ((c && takeb(h)) || look(h)) { } }",
            Some(("LOAN_UNAVAILABLE", 58)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn branches_compose_with_loops_assignments_and_calls() {
    for (function, expected) in [
        (
            "fun f(own h: R, c: Boolean) { while (c && look(h)) { }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { while (c || takeb(h)) { break } }",
            None,
        ),
        // L0131 "h" @48：回边把右操作数中的移动带回下一轮。
        (
            "fun f(own h: R, c: Boolean) { while (c && takeb(h)) { } }",
            Some(("MOVE_UNAVAILABLE", 48)),
        ),
        (
            "fun f(own h: R, c: Boolean) { var k = h; if (c && poke(&k)) { }; take(k) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { var k = h; val b = c && poke(&k) && look(k); take(k) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean) { var k = h; val b = c && takeb(k); k = R(2); take(k) }",
            None,
        ),
        // L0131 "k" @79
        (
            "fun f(own h: R, c: Boolean) { var k = h; if (c && takeb(k)) { k = R(1) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 79)),
        ),
        // L0131 "k" @88
        (
            "fun f(own h: R, c: Boolean) { var k = h; if (c && takeb(k)) { } else { k = R(1) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 88)),
        ),
        (
            "fun f(own h: R, c: Boolean) { when { c && look(h) -> take(h); else -> take(h) } }",
            None,
        ),
        // L0131 "h" @72
        (
            "fun f(own h: R, c: Boolean) { when { c && takeb(h) -> { }; else -> take(h) } }",
            Some(("MOVE_UNAVAILABLE", 72)),
        ),
        // 调用实参中的分支：其后的调用在汇合块中发出。
        (
            "fun f(own h: R, own k: R, c: Boolean) { two(h, c && takeb(k)) }",
            None,
        ),
        // L0131 "k" @68
        (
            "fun f(own h: R, own k: R, c: Boolean) { two(h, c && takeb(k)); take(k) }",
            Some(("MOVE_UNAVAILABLE", 68)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn branches_keep_borrow_locals_and_loop_sources_held() {
    // 含 `&&` 的块不是直线块，借用局部持有到作用域退出（P2）；`for` 的 source 借用覆盖整个循环体（P3）。
    for (function, expected) in [
        // L0135 "h" @69
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); if (c && takeh(h)) { }; look(x) }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        // L0135 "h" @78
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); if (c && takeh(h)) { } }",
            Some(("LOAN_CONFLICT", 78)),
        ),
        // L0135 "h" @84
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); val b = c && look(x); val g = h }",
            Some(("LOAN_CONFLICT", 84)),
        ),
        // L0135 "h" @94
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); val b = c && lookh(h); val g = h }",
            Some(("LOAN_CONFLICT", 94)),
        ),
        // L0135 "l" @66
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c && takel(l)) { break } } }",
            Some(("LOAN_CONFLICT", 66)),
        ),
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c && look(r)) { break } }; takel(l) }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn shapes_the_branches_do_not_cover_stay_out_of_scope() {
    for function in [
        // L0133：交付借用元素。
        "fun f(own l: List<R>, c: Boolean) { for (r in l) { val b = c && takeb(r) } }",
        // L0131、L0135：同一调用中先保留根，后续操作数再触及它。
        "fun f(own h: R, c: Boolean) { two(h, c && look(h)) }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}

#[test]
fn non_null_and_elvis_operands_are_consumed_in_read_positions() {
    // Guide 09：成员 receiver、Borrow 实参、条件与字符串插值中的 `h!!` 与 `?:` 同样整体消费 `h`，
    // 被选中的臂同样被消费；随后再用报 L0131（剩余分组 4）。期望值经前端核对。
    for (function, expected) in [
        (
            "fun f(own h: R?, own k: R, c: Boolean) { val x = h ?: k }",
            None,
        ),
        (
            "fun f(own h: R?, own k: R) { val b = look(h ?: k); take(k) }",
            Some(("MOVE_UNAVAILABLE", 56)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { look(h!!); lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { look(h ?: R(1)); lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 54)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { if (h!!.id > 0) { }; lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 58)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { val s = \"${h!!.id}\"; lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 58)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { val b = (h!!.id > 0) && c; lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 64)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { while (c && h!!.id > 0) { } }",
            Some(("MOVE_UNAVAILABLE", 43)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { val b = c || look(h!!); lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 61)),
        ),
        (
            "fun f(own h: R?, c: Boolean) { val b = c && (h ?: R(1)).id > 0; lookn(h) }",
            Some(("LOAN_UNAVAILABLE", 70)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
