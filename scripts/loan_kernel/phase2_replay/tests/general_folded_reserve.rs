//! 通用投影：同一调用中，前面经成员折算为整根共享借用的实参（多级字段链 `h.a.id`、枚举变体载荷
//! `e.op`），被后续操作数再次触及（SPEC-1005）。后续操作数对该根只作共享使用时，与整根共享保留
//! 相同：以隐藏共享借用覆盖其求值，照常投影；对该根有移出、独占借用或写入时，整根保留会把前端按
//! 字段判定不重叠的访问判为冲突，仍报告范围外。期望值与 `kovenc check` 的前端诊断逐例对照，偏移从
//! `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val id: Int)\n\
class H(var a: R, var b: R)\n\
enum class E {\n    Num(n: Int),\n    Bin(op: Int, r: R)\n}\n\
fun take(own r: R): Int = 1\n\
fun look(r: R): Int = 1\n\
fun bump(inout r: R): Int = 1\n\
fun lookh(h: H): Int = 1\n\
fun takeh(own h: H): Int = 1\n\
fun bumph(inout h: H): Int = 1\n\
fun gi(a: Int, n: Int) {}\n";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn later_shared_uses_of_a_folded_member_root_are_projected() {
    for (function, expected) in [
        (
            "fun f() { val h = H(R(1), R(2)); gi(h.a.id, look(h.b)) }",
            None,
        ),
        (
            "fun f() { val h = H(R(1), R(2)); gi(h.a.id, lookh(h)) }",
            None,
        ),
        (
            "fun f() { val h = H(R(1), R(2)); gi(h.a.id, look(h.a)) }",
            None,
        ),
        ("fun f(e: H) { gi(e.a.id, look(e.b)) }", None),
        (
            "fun f(c: Boolean) { val h = H(R(1), R(2)); gi(h.a.id, if (c) { lookh(h) } else { 2 }) }",
            None,
        ),
        // 枚举变体载荷（`conformance/programs/expr_eval` 的 `combine(e.op, eval(e.left.value)?, …)`）。
        (
            "fun f(e: E): Int = when (e) {\n    is E.Num -> 0\n    is E.Bin -> { gi(e.op, look(e.r)); 1 }\n}",
            None,
        ),
        // 调用之后的使用照常检查（L0131 `h` @72）。
        (
            "fun f() { val h = H(R(1), R(2)); gi(h.a.id, look(h.b)); takeh(h); lookh(h) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn other_accesses_to_a_folded_member_root_stay_out_of_scope() {
    for function in [
        // 移出兄弟字段（前端 L0132）、独占借用兄弟字段（前端接受）：整根保留会误判冲突。
        "fun f() { var h = H(R(1), R(2)); gi(h.a.id, take(h.b)) }",
        "fun f() { var h = H(R(1), R(2)); gi(h.a.id, bump(&h.b)) }",
        // 移出或独占借用整根（前端 L0135）。
        "fun f() { var h = H(R(1), R(2)); gi(h.a.id, takeh(h)) }",
        "fun f() { var h = H(R(1), R(2)); gi(h.a.id, bumph(&h)) }",
        "fun f(e: E): Int = when (e) {\n    is E.Num -> 0\n    is E.Bin -> { gi(e.op, take(e.r)); 1 }\n}",
        // 操作数内的语句：绑定移出兄弟字段或整根、重新赋值整根、独占借用兄弟字段（复审补充，覆盖
        // `touches_shared_only` 的绑定、替换与独占借用分支；写入在调用实参内另有闸门）。
        "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { val z = h.b; 1 } else { 2 }) }",
        "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { val z = h; 1 } else { 2 }) }",
        "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { h = H(R(5), R(6)); 1 } else { 2 }) }",
        "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { bump(&h.b) } else { 2 }) }",
    ] {
        let error = project(&format!("{PRE}{function}\n"), "f").err();
        assert_eq!(
            error.as_deref(),
            Some("general: operand touches a root reserved by the same call"),
            "{function}"
        );
    }
}
