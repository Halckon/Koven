//! 通用投影：值位置 `if`/`when` 中的 `return`、`break`、`continue`。外层调用只求值了部分实参时跳转离开，
//! 前端认为已求值的 own 实参被取走（`continue` 后下一轮 L0131），Borrow、Inout 实参与尚未求值的实参不受
//! 影响；臂内嵌套循环的 `break`、`continue` 只影响该循环内开始的调用。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端首条诊断；偏移从 `fun f` 起算，None 为双方接受。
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
fun takeh(own h: H) {}\n\
fun takel(own l: List<R>): Boolean = true\n\
fun look(r: R): Boolean = true\n\
fun lookn(r: R?): Boolean = true\n\
fun two(own a: R, b: Boolean) {}\n\
fun twol(own a: List<R>, b: Boolean) {}\n\
fun mk2(own a: R, n: Int): R = a\n\
fun view(h: H): borrow R from h = h.r\n\
class Holder(val a: R, val n: Int)\n\
fun poke(inout r: R): Boolean = true\n\
fun twob(a: R, b: Boolean) {}\n\
fun twoi(inout a: R, b: Boolean) {}\n\
fun three(own a: R, b: Boolean, own c: R) {}\n";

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
fn a_jump_takes_the_owned_operands_already_evaluated() {
    // 去掉“跳转时取走已求值的 own 实参”会使 `continue`、`break` 之后的 L0131 被静默接受；
    // 不按循环层数过滤会使臂内嵌套循环的 `break` 误取外层实参，被拒绝的接受例会暴露这一点。
    for (function, expected) in [
        // L0131 "k" @69
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, if (d) { continue } else { true }); k = R(1) } }",
            Some(("MOVE_UNAVAILABLE", 69)),
        ),
        // L0131 "k" @122
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, if (d) { break } else { true }); k = R(1) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 122)),
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, if (d) { break } else { true }); k = R(1) } }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { two(h, if (d) { return } else { true }) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (c) { twob(h, if (d) { continue } else { true }) }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { twoi(&k, if (d) { break } else { true }) }; take(k) }",
            None,
        ),
        // L0131 "k" @130
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { val x = Holder(k, if (d) { break } else { 1 }); k = R(2) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 130)),
        ),
        // L0131 "k" @130
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(mk2(k, if (d) { break } else { 1 }), true); k = R(2) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 130)),
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, if (d) { while (c) { break }; true } else { false }); k = R(2) }; take(k) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, if (d) { for (i in 0..2) { continue }; true } else { false }); k = R(2) }; take(k) }",
            None,
        ),
        // L0131 "k" @158
        (
            "fun f(own h: R, own g: R, c: Boolean, d: Boolean) { var k = h; var m = g; while (c) { three(k, if (d) { break } else { true }, m); k = R(2); m = R(3) }; take(k); take(m) }",
            Some(("MOVE_UNAVAILABLE", 158)),
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { val x = if (d) { break } else { 1 }; take(k); k = R(2) }; take(k) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { val x = if (d) { take(h); return } else { 1 }; take(h) }",
            None,
        ),
        // L0131 "h" @107
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (c) { val x = if (d) { take(h); break } else { 1 } }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 107)),
        ),
        // L0131 "h" @94
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (c) { val x = if (d) { continue } else { take(h); 1 } } }",
            Some(("MOVE_UNAVAILABLE", 94)),
        ),
        // L0131 "k" @69
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, when { d -> continue; else -> true }); k = R(1) } }",
            Some(("MOVE_UNAVAILABLE", 69)),
        ),
        (
            "fun f(own h: R, d: Boolean): Int { val x = if (d) { return 1 } else { take(h); 2 }; return x }",
            None,
        ),
        // L0131 "k" @127
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { var k = h; while (c) { two(k, d || if (c) { break } else { true }); k = R(1) }; take(k) }",
            Some(("MOVE_UNAVAILABLE", 127)),
        ),
        (
            "fun f(own h: H, own k: R, d: Boolean) { borrow val b = view(h); two(k, if (d) { return } else { true }); look(b) }",
            None,
        ),
        // L0135 "h" @86
        (
            "fun f(own h: H, own k: R, d: Boolean) { borrow val b = view(h); two(k, if (d) { takeh(h); return } else { true }); look(b) }",
            Some(("LOAN_CONFLICT", 86)),
        ),
        // L0131 "k" @65
        (
            "fun f(own l: List<R>, own k: R, d: Boolean) { for (r in l) { two(k, if (d) { break } else { true }) } }",
            Some(("MOVE_UNAVAILABLE", 65)),
        ),
        // L0135 "l" @56
        (
            "fun f(own l: List<R>, d: Boolean) { for (r in l) { twol(l, if (d) { break } else { true }) } }",
            Some(("LOAN_CONFLICT", 56)),
        ),
        // L0131 "m" @76
        (
            "fun f(own l: List<R>, own k: R, d: Boolean) { var m = k; for (r in l) { two(m, if (d) { continue } else { true }); m = R(1) } }",
            Some(("MOVE_UNAVAILABLE", 76)),
        ),
        // L0131 "m" @129
        (
            "fun f(own l: List<R>, own k: R, d: Boolean) { var m = k; for (r in l) { two(m, if (d) { break } else { true }); m = R(1) }; take(m) }",
            Some(("MOVE_UNAVAILABLE", 129)),
        ),
        (
            "fun f(own x: R?, own k: R): Unit { two(k, when (x) { null -> true; else -> { lookn(x); return } }) }",
            None,
        ),
        // L0131 "k" @105
        (
            "fun f(own x: R?, own k: R): Unit { two(k, when (x) { null -> true; else -> { lookn(x); return } }); take(k) }",
            Some(("MOVE_UNAVAILABLE", 105)),
        ),
        // L0131 "m" @74
        (
            "fun f(own x: R?, own k: R, c: Boolean): Unit { var m = k; while (c) { two(m, when (x) { null -> true; else -> continue }); m = R(1) } }",
            Some(("MOVE_UNAVAILABLE", 74)),
        ),
        (
            "fun f(own k: R, c: Boolean, d: Boolean): Unit { var m = k; while (c) { if (if (d) { break } else { c }) { take(m); m = R(2) } }; take(m) }",
            None,
        ),
        // L0131 "m" @136
        (
            "fun f(own k: R, c: Boolean, d: Boolean): Unit { var m = k; while (c) { two(mk2(m, 1), if (d) { break } else { true }); m = R(2) }; take(m) }",
            Some(("MOVE_UNAVAILABLE", 136)),
        ),
        (
            "fun f(own k: R, c: Boolean, d: Boolean): Unit { var m = k; while (c) { two(R(m.id), if (d) { break } else { true }) }; take(m) }",
            None,
        ),
        (
            "fun f(own k: R, c: Boolean, d: Boolean): Int { var m = k; while (c) { two(m, if (d) { return 1 } else { true }); m = R(2) }; take(m); return 0 }",
            None,
        ),
        (
            "fun f(own k: R, c: Boolean, d: Boolean) { var m = k; while (c) { val s = \"${m.id}${if (d) { break } else { 1 }}\"; take(m); m = R(1) } }",
            None,
        ),
        // L0131 "m" @77（回边）与 @139（循环之后，出口状态含 continue 路径的移出）；内核报循环之后
        // 的使用（SPEC-1004）。
        (
            "fun f(own k: R, c: Boolean, d: Boolean) { var m = k; while (c) { val y = mk2(m, if (d) { continue } else { 1 }); take(y); m = R(1) }; take(m) }",
            Some(("MOVE_UNAVAILABLE", 139)),
        ),
        // L0131 "m" @73（回边）与 @116（循环之后）；内核报循环之后的使用（SPEC-1004）。
        (
            "fun f(own k: R, c: Boolean, d: Boolean) { var m = k; while (c) { m = mk2(m, if (d) { continue } else { 1 }) }; take(m) }",
            Some(("MOVE_UNAVAILABLE", 116)),
        ),
        (
            "fun f(own k: R, d: Boolean) { val y = mk2(k, if (d) { return } else { 1 }); take(y) }",
            None,
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (c) { val x = if (d) { break } else { 1 } }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { val x = if (d) { return } else { 1 }; take(h) }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_returned_value_that_touches_a_reserved_root_stays_out_of_scope() {
    // L0131 "m"：`return m` 时 `m` 已作为同一调用的实参被取走；沿用“后续操作数触及已保留的根”。
    let function = "fun f(own k: R, c: Boolean, d: Boolean): R { var m = k; while (c) { two(m, if (d) { return m } else { true }); m = R(2) }; return m }";
    assert!(
        project(&format!("{PRE}{function}\n"), "f").is_err(),
        "{function}"
    );
}

#[test]
fn a_jump_inside_an_unprojected_index_stays_out_of_scope() {
    // Borrow 实参的字段或下标链不逐项投影，下标中的跳转会被忽略：前端对之后使用 `k` 报 L0131
    // （第六切片复审发现，改动之前已存在）。
    for function in [
        "fun f(own h: H, own g: R, c: Boolean, d: Boolean) { var k = g; while (c) { take(k); look(h.l[if (d) { break } else { 0 }]); k = R(1) }; take(k) }",
        "fun f(own h: H, own g: R, c: Boolean, d: Boolean) { var k = g; while (c) { two(k, look(h.l[if (d) { continue } else { 0 }])); k = R(1) } }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}
