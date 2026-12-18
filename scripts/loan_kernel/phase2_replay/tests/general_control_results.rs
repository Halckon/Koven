//! 通用投影：`if`/`when` 的结果值。前端 `control_result_usage` 按控制表达式的类型决定各臂尾值的
//! 用途：移动专属时移出（语句位置也一样），否则只读取。值位置不含跳转的 `if`/`when` 由此纳入投影，
//! 同时修正主干上语句级 `if (d) h else R(1); take(h)` 被内核接受、前端报 L0131 的缺口。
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
fun takeh(own h: H) {}\n\
fun takeb(own r: R): Boolean = true\n\
fun look(r: R): Boolean = true\n\
fun lookh(h: H): Boolean = true\n\
fun lookn(r: R?): Boolean = true\n\
fun two(own a: R, b: Boolean) {}\n\
fun mk(n: Int): R = R(n)\n\
fun view(h: H): borrow R from h = h.r\n\
fun mkh(): H = H(R(1), listOf<R>())\n\
class N(val r: R?, val n: Int)\n\
fun mkn(): N = N(R(1), 1)\n\
fun mkl(): List<R?> = listOf()\n\
fun pair2(a: R, b: Boolean) {}\n";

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
fn branch_tails_of_a_move_only_control_expression_are_moved() {
    // 臂尾的移动在汇合后是“可能已移动”；嵌套的 `if`/`when` 按自身类型处理；Copyable 结果只读取。
    // 去掉“按类型移出臂尾”会使语句级与值位置的 L0131 例子被静默接受。
    for (function, expected) in [
        // L0135 "h" @94
        (
            "fun f(own h: H, d: Boolean) { borrow val b = view(h); look(b); val n = if (d) 1 else 2; takeh(h) }",
            Some(("LOAN_CONFLICT", 94)),
        ),
        // L0135 "h" @97
        (
            "fun f(own h: H, d: Boolean) { borrow val b = view(h); val n = if (d) b.id else 2; look(b); takeh(h) }",
            Some(("LOAN_CONFLICT", 97)),
        ),
        // L0135 "h" @88
        (
            "fun f(own h: H, d: Boolean) { borrow val b = view(h); val n = if (d) b.id else 2; takeh(h) }",
            Some(("LOAN_CONFLICT", 88)),
        ),
        // L0131 "h" @61
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (c) { if (d) h else R(1) } }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (if (d) look(h) else c) { }; take(h) }",
            None,
        ),
        // L0131 "h" @62
        (
            "fun f(own h: R, c: Boolean, d: Boolean) { while (if (d) takeb(h) else c) { } }",
            Some(("MOVE_UNAVAILABLE", 62)),
        ),
        // L0131 "h" @63
        (
            "fun f(own h: R, d: Boolean) { if (d) { h } else { R(1) }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 63)),
        ),
        // L0131 "h" @66
        (
            "fun f(own h: R, d: Boolean) { if (d) { h } else { R(1) }.id; take(h) }",
            Some(("MOVE_UNAVAILABLE", 66)),
        ),
        (
            "fun f(own h: R, d: Boolean) { if (d) { h }; take(h) }",
            None,
        ),
        // L0131 "h" @55
        (
            "fun f(own h: R, d: Boolean) { if (d) h else R(1); take(h) }",
            Some(("MOVE_UNAVAILABLE", 55)),
        ),
        (
            "fun f(own h: R, d: Boolean) { if (d) look(h) else false; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { two(R(1), if (d) { take(h); true } else { look(h) }) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { val b = look(if (d) h else R(1)) }",
            None,
        ),
        // L0131 "h" @69
        (
            "fun f(own h: R, d: Boolean) { val b = look(if (d) h else R(1)); take(h) }",
            Some(("MOVE_UNAVAILABLE", 69)),
        ),
        (
            "fun f(own h: R, d: Boolean) { val n = (if (d) h else R(1)).id }",
            None,
        ),
        // L0131 "h" @68
        (
            "fun f(own h: R, d: Boolean) { val n = (if (d) h else R(1)).id; take(h) }",
            Some(("MOVE_UNAVAILABLE", 68)),
        ),
        (
            "fun f(own h: R, d: Boolean) { val n = if (d) h.id else 2; take(h) }",
            None,
        ),
        // L0131 "h" @73
        (
            "fun f(own h: R, d: Boolean) { val s = \"${(if (d) h else R(1)).id}\"; take(h) }",
            Some(("MOVE_UNAVAILABLE", 73)),
        ),
        (
            "fun f(own h: R, d: Boolean) { val s = \"${if (d) h.id else 0}\"; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { val x = if (d) { take(h); 1 } else { 2 } }",
            None,
        ),
        // L0131 "h" @65
        (
            "fun f(own h: R, d: Boolean) { val y = (if (d) h else R(1)); take(h) }",
            Some(("MOVE_UNAVAILABLE", 65)),
        ),
        // L0131 "h" @65
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) (h) else R(1); take(h) }",
            Some(("MOVE_UNAVAILABLE", 65)),
        ),
        // L0131 "h" @78
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) { val g = h; g } else R(1); take(h) }",
            Some(("MOVE_UNAVAILABLE", 78)),
        ),
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) { val g = h; g } else R(1); take(y) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) h else h }",
            None,
        ),
        // L0131 "h" @60
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) h else h; take(h) }",
            Some(("MOVE_UNAVAILABLE", 60)),
        ),
        // L0131 "y" @91
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) h else R(1); val z = if (d) y else R(2); take(y) }",
            Some(("MOVE_UNAVAILABLE", 91)),
        ),
        (
            "fun f(own h: R, d: Boolean) { val y = if (d) mk(h.id) else h; take(y) }",
            None,
        ),
        // L0131 "h" @70
        (
            "fun f(own h: R, d: Boolean) { var k = R(0); k = if (d) h else k; take(h) }",
            Some(("MOVE_UNAVAILABLE", 70)),
        ),
        (
            "fun f(own h: R, d: Boolean) { var k = R(0); k = if (d) h else k; take(k) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean) { var y = R(3); y = if (d) h else R(1); take(y) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean): R { if (d) { return h }; return if (d) h else R(1) }",
            None,
        ),
        (
            "fun f(own h: R, d: Boolean): R { return if (d) h else R(1) }",
            None,
        ),
        ("fun f(own h: R, d: Boolean): R = if (d) h else R(1)", None),
        // L0131 "h" @114
        (
            "fun f(own h: R, n: Int, m: Int) { val y = when (n) { 1 -> when (m) { 2 -> h; else -> R(3) }; else -> R(1) }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 114)),
        ),
        (
            "fun f(own h: R, n: Int, m: Int) { val y = when (n) { 1 -> when (m) { 2 -> h; else -> R(3) }; else -> R(1) }; take(y) }",
            None,
        ),
        (
            "fun f(own h: R, n: Int) { val y = when (n) { 1 -> { val z = R(2); z }; else -> h }; take(y) }",
            None,
        ),
        // L0131 "h" @74
        (
            "fun f(own h: R, n: Int) { val y = when (n) { 1 -> h; else -> R(1) }; take(h) }",
            Some(("MOVE_UNAVAILABLE", 74)),
        ),
        (
            "fun f(own h: R, n: Int) { val y = when (n) { 1 -> h; else -> R(1) }; take(y) }",
            None,
        ),
        (
            "fun f(own h: R, n: Int) { when (n) { 1 -> h }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, n: Int) { when (n) { 1 -> h; else -> { } }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, n: Int) { when (n) { 1 -> h; else -> look(h) }; take(h) }",
            None,
        ),
        (
            "fun f(own h: R, n: Int) { when (n) { 1 -> h; else -> R(1) }; take(h) }",
            None,
        ),
        // L0131 "k" @99
        (
            "fun f(own h: R, own k: R, d: Boolean, e: Boolean) { val y = if (d) h else if (e) k else R(1); take(k) }",
            Some(("MOVE_UNAVAILABLE", 99)),
        ),
        (
            "fun f(own h: R, own k: R, d: Boolean, e: Boolean) { val y = if (d) h else if (e) k else R(1); take(y) }",
            None,
        ),
        // L0131 "k" @81
        (
            "fun f(own h: R, own k: R, d: Boolean) { two(h, if (d) takeb(k) else false); take(k) }",
            Some(("MOVE_UNAVAILABLE", 81)),
        ),
        // L0131 "h" @73
        (
            "fun f(own h: R, own k: R, d: Boolean) { two(if (d) h else k, true); take(h) }",
            Some(("MOVE_UNAVAILABLE", 73)),
        ),
        // L0131 "k" @73
        (
            "fun f(own h: R, own k: R, d: Boolean) { two(if (d) h else k, true); take(k) }",
            Some(("MOVE_UNAVAILABLE", 73)),
        ),
        ("fun f(own h: R) { h; take(h) }", None),
        (
            "fun f(own l: List<R>, d: Boolean) { for (r in l) { val y = if (d) R(2) else R(1); take(y) } }",
            None,
        ),
        (
            "fun f(own l: List<R>, d: Boolean) { val n = if (d) { for (r in l) { look(r) }; 1 } else 2; take(R(n)) }",
            None,
        ),
        // L0131 "x" @74
        (
            "fun f(own x: R?): R { val y = when (x) { null -> R(1); else -> x }; lookn(x); return y }",
            Some(("LOAN_UNAVAILABLE", 74)),
        ),
        (
            "fun f(own x: R?): R = when (x) { null -> R(1); else -> x }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_borrowed_parameter_as_a_tail_value_is_rejected_by_the_kernel() {
    // L0133 "h" @41：Borrow 形参是 Shared 根，作尾值即移出；借用局部作尾值同上（SPEC-1037）。
    assert_eq!(
        judged("fun f(h: R, d: Boolean) { val y = if (d) h else R(1) }"),
        Some(("MOVE_BORROWED", 41))
    );
    assert_eq!(
        judged("fun f(own h: H, d: Boolean) { borrow val b = view(h); val y = if (d) b else R(2) }"),
        Some(("MOVE_BORROWED", 69))
    );
}

#[test]
fn shapes_the_projection_does_not_cover_stay_out_of_scope() {
    // 借用元素作尾值（L0133；借用形参和借用局部作尾值由内核拒绝，见上；字段作尾值见
    // general_component_moves），同一调用中再触及已保留的根，
    // 以及臂内的借用调用。值位置的跳转见 general_control_jumps。
    for function in [
        "fun f(own h: H, d: Boolean) { val y = if (d) { borrow val b = view(h); look(b); R(1) } else R(2); takeh(h) }",
        "fun f(own h: H, d: Boolean) { val y = if (d) { borrow val b = view(h); R(b.id) } else R(2); takeh(h) }",
        "fun f(own h: R, d: Boolean) { two(h, if (d) { take(h); return } else { true }) }",
        "fun f(own h: R, d: Boolean) { two(h, if (d) look(h) else false) }",
        "fun f(own l: List<R>, d: Boolean) { for (r in l) { val y = if (d) r else R(1) } }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}

#[test]
fn moving_a_component_out_of_a_temporary_stays_out_of_scope() {
    // 前端对任何来源的移动专属字段报 L0132、元素报 L0136；此前只在根是跟踪值时报告范围外，
    // 临时值（调用、构造、控制表达式的结果）的字段被当作新值，内核静默接受（第五切片复审发现，
    // 第四、五行是主干已有的写法）。
    for function in [
        "fun f(own h: R, d: Boolean) { if (d) mkh().r else R(1); take(h) }",
        "fun f(own h: R, d: Boolean) { val r = if (d) mkh().r else R(1); take(h) }",
        "fun f(own h: R, d: Boolean) { take((if (d) mkh() else mkh()).r); take(h) }",
        "fun f(own h: R) { take(mkh().r); take(h) }",
        "fun f(own h: R, d: Boolean) { val r = H(R(1), listOf<R>()).r; take(h) }",
        "fun f(own h: R, d: Boolean) { val r = mkh().l[0]; take(h) }",
        // L0132、L0136：`!!` 同样移出被包住的字段或元素，读取位置也一样（第六切片复审发现）。
        "fun f(own g: R) { take(mkn().r!!); take(g) }",
        "fun f(own g: R) { look(mkn().r!!); take(g) }",
        "fun f(own g: R) { val i = mkn().r!!.id; take(g) }",
        "fun f(own g: R) { take((mkn().r)!!); take(g) }",
        "fun f(own g: R, d: Boolean) { take(if (d) mkn().r!! else R(3)); take(g) }",
        "fun f(own g: R) { look(mkl()[0]!!); take(g) }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}

#[test]
fn a_shared_reserved_root_moved_in_a_later_branch_conflicts() {
    // 前端 L0135 `h`：前面的 Shared 实参在后续操作数求值期间保持保留。
    let function =
        "fun f(own h: R, d: Boolean) { pair2(h, if (d) { take(h); return } else { true }) }";
    assert_eq!(judged(function), Some(("LOAN_CONFLICT", 53)), "{function}");
}
