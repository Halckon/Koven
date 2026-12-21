//! 通用投影：共享字段链按已解析的前缀保留，后续操作数仍能独占兄弟字段。
//! 枚举变体载荷等无法投影的成员继续按整根保留（SPEC-1005）。期望偏移从 `fun f` 起算。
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
fn a_reserved_prefix_distinguishes_sibling_accesses_and_root_replacement() {
    for (function, expected) in [
        (
            "fun f() { var h = H(R(1), R(2)); gi(h.a.id, take(h.b)) }",
            Some(("MOVE_COMPONENT", 51)),
        ),
        (
            "fun f() { var h = H(R(1), R(2)); gi(h.a.id, bump(&h.b)) }",
            None,
        ),
        (
            "fun f() { var h = H(R(1), R(2)); gi(h.a.id, takeh(h)) }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        (
            "fun f() { var h = H(R(1), R(2)); gi(h.a.id, bumph(&h)) }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        (
            "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { val z = h.b; 1 } else { 2 }) }",
            Some(("MOVE_COMPONENT", 73)),
        ),
        (
            "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { val z = h; 1 } else { 2 }) }",
            Some(("LOAN_CONFLICT", 71)),
        ),
        (
            "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { h = H(R(5), R(6)); 1 } else { 2 }) }",
            Some(("LOAN_CONFLICT", 63)),
        ),
        (
            "fun f(c: Boolean) { var h = H(R(1), R(2)); gi(h.a.id, if (c) { bump(&h.b) } else { 2 }) }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
    let variant = "fun f(e: E): Int = when (e) {\n    is E.Num -> 0\n    is E.Bin -> { gi(e.op, take(e.r)); 1 }\n}";
    assert_eq!(
        project(&format!("{PRE}{variant}\n"), "f").err().as_deref(),
        Some("general: operand touches a root reserved by the same call")
    );
}
