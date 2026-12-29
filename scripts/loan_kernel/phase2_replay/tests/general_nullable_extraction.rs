//! 非空断言与 Elvis 的提取（剩余分组 4）。Guide 09“共同求值、证明与 owner 原则”与“非空断言 `!!`”：
//! 从移动专属 nullable owner 取 Value 时消费整个 owner，读取位置（成员 receiver、Borrow 实参）同样
//! 如此；Elvis 的右操作数只在左侧为 null 时求值，交出的值同样被消费。期望值逐例经前端
//! （`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun mk(): Res = Res(1)\n\
fun run(own r: Res): Res = r\n\
fun idr(own r: Res): Res = r\n\
fun mkn(): Res? = null\n\
fun idn(own r: Res?): Res? = r\n\
fun lookn(r: Res?): Boolean = true\n\
class W(val g: () -> Unit)\n\
fun nn(): Int? = null\n\
fun takew(own w: W): Unit {}\n\
class OptHolder(val opt: Int?, val n: Int)\n\
fun takeoh(own h: OptHolder): Unit {}\n";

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

fn verdicts(cases: &[(&str, Option<(&'static str, usize)>)]) {
    for (function, expected) in cases {
        assert_eq!(projected(function), Ok(*expected), "{function}");
    }
}

#[test]
fn non_null_assertion_consumes_the_whole_owner() {
    verdicts(&[
        ("fun f(own x: Res?) { val y = x!!; eat(y) }", None),
        ("fun f(own x: Res?): Res = x!!", None),
        (
            "fun f(own x: Res?) { if (x != null) { look(x) }; val y = x!! }",
            None,
        ),
        // 读取位置同样消费：Borrow 实参、成员 receiver（前端 L0131）。
        (
            "fun f(own x: Res?) { val y = x!!; look(x!!) }",
            Some(("MOVE_UNAVAILABLE", 39)),
        ),
        (
            "fun f(own x: Res?) { look(x!!); look(x!!) }",
            Some(("MOVE_UNAVAILABLE", 37)),
        ),
        (
            "fun f(own x: Res?) { val n = x!!.n; val y = x }",
            Some(("MOVE_UNAVAILABLE", 44)),
        ),
        // 前端 L0133：从借用形参提取。
        (
            "fun f(x: Res?) { val y = x!! }",
            Some(("MOVE_BORROWED", 25)),
        ),
        // Copyable 内值是复制，原值仍可用。
        (
            "fun f(own x: Int?, own r: Res) { val n = x ?: 0; val m = x!!; eat(r) }",
            None,
        ),
    ]);
}

#[test]
fn elvis_consumes_its_left_operand_and_the_null_arm() {
    verdicts(&[
        ("fun f(own x: Res?) { val y = x ?: mk(); eat(y) }", None),
        ("fun f(own x: Res?): Res { return x ?: mk() }", None),
        // 右侧的跳转离开当前路径，汇合只来自非空边。
        (
            "fun f(own x: Res?): Int { val y = x ?: return 1; eat(y); return 0 }",
            None,
        ),
        (
            "fun f(own x: Res?, c: Boolean): Int { val y = x ?: if (c) { return 1 } else mk(); eat(y); return 0 }",
            None,
        ),
        // 左操作数整体被消费（前端 L0131），读取位置同样如此。
        (
            "fun f(own x: Res?) { val y = x ?: mk(); val z = x }",
            Some(("MOVE_UNAVAILABLE", 48)),
        ),
        (
            "fun f(own x: Res?) { look(x ?: mk()); val z = x }",
            Some(("MOVE_UNAVAILABLE", 46)),
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: r; val z = x ?: mk() }",
            Some(("MOVE_UNAVAILABLE", 57)),
        ),
        // 右操作数只在 null 边求值，汇合后“可能已移动”（前端 L0131）。
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: r; eat(r) }",
            Some(("MOVE_UNAVAILABLE", 53)),
        ),
        (
            "fun f(own x: Res?, own r: Res) { look(x ?: r); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 51)),
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: run(r); look(r) }",
            Some(("LOAN_UNAVAILABLE", 59)),
        ),
        (
            "fun f(own x: Res?, own r: Res, c: Boolean) { val y = x ?: if (c) r else mk(); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 82)),
        ),
        (
            "fun f(own x: Res?, own r: Res): Int { val y = x ?: return 1; eat(r); eat(r); return 0 }",
            Some(("MOVE_UNAVAILABLE", 73)),
        ),
    ]);
}

#[test]
fn safe_member_results_are_copies() {
    // 安全成员结果（`x?.n`）是可复制值，Elvis 不移出 `x`（前端接受；再次提取报 L0131 `x`）。
    verdicts(&[
        ("fun f(own x: Res?) { val n = x?.n ?: 0; eat(x!!) }", None),
        (
            "fun f(own x: Res?) { val n = x?.n ?: 0; eat(x!!); eat(x!!) }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
    ]);
}

#[test]
fn extraction_from_container_elements_is_rejected() {
    // 容器元素（L0136 "l[0]" @42）不能整体交出：`!!` 由内核拒绝；Elvis 左侧仍报告范围外
    // （不在前端选定的形状内）。
    verdicts(&[(
        "fun f(own l: MutableList<Res?>) { val y = l[0]!! }",
        Some(("MOVE_ELEMENT", 42)),
    )]);
    let function = "fun f(own l: MutableList<Res?>) { val y = l[0] ?: mk() }";
    assert!(projected(function).is_err(), "{function}");
}

#[test]
fn the_left_owner_moves_only_on_the_non_null_edge() {
    // Guide 09：null 判别只读取 nullable source，提取只在非空边执行；null 边上左根仍可用（复审）。
    verdicts(&[
        ("fun f(own x: Res?) { val a = x ?: idr(x!!) }", None),
        ("fun f(own x: Res?) { val a = x ?: x!! }", None),
        (
            "fun f(own x: Res?, own r: Res) { val a = x ?: if (lookn(x)) r else mk() }",
            None,
        ),
        (
            "fun f(own x: Res?, own r: Res) { val a = x ?: if (x == null) r else mk() }",
            None,
        ),
    ]);
}

#[test]
fn copyable_results_are_judged_whatever_the_left_operand() {
    // 结果 Copyable 时前端总有选择（复制），右侧读取移动专属根的字段照常判定。
    verdicts(&[
        ("fun f(own r: Res) { val n = nn() ?: r.n; eat(r) }", None),
        (
            "fun f(own r: Res) { eat(r); val n = nn() ?: r.n }",
            Some(("LOAN_UNAVAILABLE", 46)),
        ),
    ]);
}

#[test]
fn a_temporary_left_operand_moves_the_named_fallback() {
    // SPEC-1561：左侧是临时值时，移动专属的右侧同样移交给结果。
    verdicts(&[
        (
            "fun f(own r: Res) { val a = mkn() ?: r; eat(r) }",
            Some(("MOVE_UNAVAILABLE", 44)),
        ),
        ("fun f(own r: Res) { look(mkn() ?: r) }", None),
        (
            "fun f(own x: Res?) { val a = x ?: mkn() ?: idr(x!!) }",
            None,
        ),
    ]);
}

#[test]
fn elvis_shapes_outside_the_frontend_selection_stay_out_of_scope() {
    // 前端 `elvis_selection` 只为“移动专属、无闭包存储的具名 nullable 局部”建立左侧移出；含函数值的
    // 类型两侧仍按读取检查。左侧触及移动专属跟踪值的其他形状也报告范围外（复审）。
    for function in [
        "fun f(own x: Res?, own r: Res) { val a = idn(x) ?: r; eat(r) }",
        "fun f(own x: W?, own y: W) { val a = x ?: y; takew(y) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn copyable_elvis_reads_borrowed_locals_and_parameters() {
    // SPEC-1121：结果 Copyable 的 Elvis 两侧都是复制/读取，不消费借用局部或借用形参；
    // 来源在借用期间被交付仍由内核按 LOAN_CONFLICT / LOAN_UNAVAILABLE 拒绝。
    verdicts(&[
        (
            "fun f(own h: OptHolder) { borrow val p = h.opt; val k = p ?: 0 }",
            None,
        ),
        (
            "fun f(own h: OptHolder) { borrow val p = h.opt; takeoh(h); val k = p ?: 0 }",
            Some(("LOAN_CONFLICT", 55)),
        ),
        (
            "fun f(own h: OptHolder) { borrow val p = h.n; val k = nn() ?: p }",
            None,
        ),
        (
            "fun f(own h: OptHolder) { borrow val p = h.n; takeoh(h); val k = nn() ?: p }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f(h: OptHolder) { borrow val p = h.opt; val k = p ?: 0 }",
            None,
        ),
        (
            "fun f(h: OptHolder) { borrow val p = h.n; val k = nn() ?: p }",
            None,
        ),
        (
            "fun f(h: OptHolder) { borrow val p = h.opt; borrow val q = h.n; val k = (p) ?: (q) }",
            None,
        ),
        (
            "fun f(h: OptHolder, c: Boolean): Int { borrow val p = h.opt; borrow val q = h.n; return p ?: if (c) return 1 else q }",
            None,
        ),
        (
            "fun f(own h: OptHolder) { var x: Int? = 1; val k = x ?: h.n; takeoh(h) }",
            None,
        ),
        (
            "fun f(own h: OptHolder) { var x: Int? = 1; takeoh(h); val k = x ?: h.n }",
            Some(("LOAN_UNAVAILABLE", 69)),
        ),
    ]);
}
