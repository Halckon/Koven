//! P0-1：PR #964（SPEC-1233..1241）Elvis 扩展与括号分组修复的所有权影子回归合同。
//! 覆盖：
//! - Copyable 字段投影/值类构造/算术/if-when 左右侧回退与 65 层括号分组；
//! - MoveOnly / 自有调用临时值在 `var` 初始化、重赋值、带括号分组及 `if`/`when` 表达式体中的
//!   消费与 `MOVE_UNAVAILABLE` / `LOAN_UNAVAILABLE`（前端 L0131）一致性。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
value class Pair(val a: Int, val b: Int)\n\
fun eat(own r: Res): Unit {}\n\
fun eatS(own s: String): Unit {}\n\
fun mk(): Res = Res(1)\n\
fun maybeText(k: Int): String? = if (k > 0) \"ok\" else null\n\
fun doubleAdd(k: Int): Int = k * 2 + 1\n\
fun nn(): Int? = null\n\
class OptHolder(val opt: Int?, val n: Int)\n\
fun takeoh(own h: OptHolder): Unit {}\n";

fn projected_code(function: &str) -> Result<Option<&'static str>, String> {
    let source = format!("{PRE}{function}\n");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, .. }) => Ok(Some(code)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

fn assert_codes(cases: &[(&str, Option<&'static str>)]) {
    for (function, expected) in cases {
        assert_eq!(projected_code(function), Ok(*expected), "{function}");
    }
}

#[test]
fn pr964_copyable_elvis_expansions_and_deep_grouping_agree_in_shadow() {
    let open = "(".repeat(65);
    let close = ")".repeat(65);
    let deep_pair = format!(
        "fun f(own h: OptHolder, x: Pair?, k: Int): Pair {{ val p = x ?: Pair({open}k{close}, h.n); takeoh(h); return p }}"
    );
    let deep_pair_after_move = format!(
        "fun f(own h: OptHolder, x: Pair?, k: Int): Pair {{ takeoh(h); return x ?: Pair({open}k{close}, h.n) }}"
    );

    assert_codes(&[
        // SPEC-1233 / 1234: Copyable field, expr-arg construction & scalar binary fallbacks.
        (
            "fun f(own h: OptHolder, x: Int?, k: Int): Int { val v = x ?: (h.n * 3 + doubleAdd(k)); takeoh(h); return v }",
            None,
        ),
        (
            "fun f(own h: OptHolder, x: Int?): Int { takeoh(h); return x ?: (h.n * 3) }",
            Some("LOAN_UNAVAILABLE"),
        ),
        // SPEC-1238 / 1239 / 1240: pure if/when Copyable fallbacks (scalar & value class).
        (
            "fun f(own h: OptHolder, x: Int?, flag: Boolean): Int { val v = x ?: if (flag) h.n else 0; takeoh(h); return v }",
            None,
        ),
        (
            "fun f(own h: OptHolder, p: Pair?, k: Int): Pair { val v = p ?: when (k) { 0 -> Pair(h.n, 1); else -> Pair(2, 3) }; takeoh(h); return v }",
            None,
        ),
        (
            "fun f(own h: OptHolder, p: Pair?, k: Int): Pair { takeoh(h); return p ?: when (k) { 0 -> Pair(h.n, 1); else -> Pair(2, 3) } }",
            Some("MOVE_UNAVAILABLE"),
        ),
        // SPEC-1241: pure Copyable if/when on Elvis LHS.
        (
            "fun f(own h: OptHolder, flag: Boolean): Int { val v = (if (flag) h.opt else null) ?: 0; takeoh(h); return v }",
            None,
        ),
        (
            "fun f(own h: OptHolder, k: Int): Int { takeoh(h); return (when (k) { 0 -> h.opt; else -> null }) ?: -1 }",
            Some("LOAN_UNAVAILABLE"),
        ),
        // >64 layers of parentheses in Copyable construction fallback.
        (deep_pair.as_str(), None),
        (deep_pair_after_move.as_str(), Some("MOVE_UNAVAILABLE")),
    ]);
}

#[test]
fn pr964_parenthesized_var_init_reassignment_and_move_only_l0131_parity() {
    assert_codes(&[
        // SPEC-1235 / 1236 + P2 fix: parenthesized owned call-temp Elvis in var init & reassignment.
        (
            "fun f(k: Int) { var s = (maybeText(k) ?: \"no\"); eatS(s) }",
            None,
        ),
        (
            "fun f(k: Int) { var s = \"init\"; s = (maybeText(k) ?: \"no\"); eatS(s) }",
            None,
        ),
        (
            "fun f(k: Int) { var s = (maybeText(k) ?: \"no\"); eatS(s); eatS(s) }",
            Some("MOVE_UNAVAILABLE"),
        ),
        (
            "fun f(k: Int) { var s = \"init\"; s = (maybeText(k) ?: \"no\"); eatS(s); eatS(s) }",
            Some("MOVE_UNAVAILABLE"),
        ),
        // SPEC-1237: expression-body if / subject-less when with parenthesized Elvis.
        (
            "fun f(own x: Res?, k: Int): Res = if (k >= 0) (x ?: mk()) else mk()",
            None,
        ),
        (
            "fun f(own x: Res?, k: Int): Res = when { k > 0 -> (x ?: mk()); else -> mk() }",
            None,
        ),
        // MoveOnly named owner with parenthesized Elvis in var init & reassignment (L0131 parity).
        ("fun f(own x: Res?) { var y = (x ?: mk()); eat(y) }", None),
        (
            "fun f(own x: Res?) { var y = (x ?: mk()); val z = x }",
            Some("MOVE_UNAVAILABLE"),
        ),
        (
            "fun f(own x: Res?, own r: Res) { var y = mk(); y = (x ?: r); eat(r) }",
            Some("MOVE_UNAVAILABLE"),
        ),
        (
            "fun f(own x: Res?) { var y = mk(); y = (x ?: mk()); eat(y); eat(y) }",
            Some("MOVE_UNAVAILABLE"),
        ),
    ]);
}
