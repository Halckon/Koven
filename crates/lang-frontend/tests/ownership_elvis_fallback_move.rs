//! SPEC-1561：Elvis 右侧是整个表达式的结果。左侧为临时值时，MoveOnly 右侧与 `if` 分支尾值一样移交。
#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;
use lang_frontend::type_checking::standard_environments;

const DECLARATIONS: &str = "class Q(val n: Int)
class H(val q: Q)
fun q(k: Int): Q? = if (k == 0) null else Q(k)
fun n(k: Int): Int? = if (k == 0) null else k
fun see(x: Q): Unit {}
";

/// 两种项目布局下的诊断码；合法程序还必须通过事实校验。
fn codes(function: &str) -> Vec<String> {
    let [flat, rooted] = [false, true].map(|rooted| {
        let (_, owned) = borrow_rejection_unit::checked(
            &format!("{DECLARATIONS}{function}"),
            "main.ko",
            rooted,
            standard_environments(),
        );
        let codes: Vec<_> = owned
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(owned.validate().is_ok(), codes.is_empty(), "{function}");
        codes
    });
    assert_eq!(flat, rooted, "{function}");
    flat
}

#[test]
fn a_moved_fallback_cannot_be_read_again() {
    for function in [
        "fun f(own d: Q): Unit { val r = q(0) ?: d; see(d) }",
        "fun f(own d: Q): Unit { see(q(0) ?: d); see(d) }",
        "fun f(own d: Q): Unit { see(q(0) ?: q(1) ?: d); see(d) }",
        "fun f(own d: Q): Unit { for (i in 0..<2) { val r = q(0) ?: d } }",
        // 对照：具名左侧原本就移交右侧。
        "fun f(own x: Q?, own d: Q): Unit { val r = x ?: d; see(d) }",
    ] {
        assert_eq!(codes(function), ["L0131"], "{function}");
    }
}

#[test]
fn a_borrowed_or_projected_fallback_cannot_be_moved() {
    for (function, code) in [
        ("fun f(d: Q): Q = q(0) ?: d", "L0133"),
        ("fun f(d: Q): Unit { see(q(0) ?: d) }", "L0133"),
        ("fun f(inout d: Q): Unit { val r = q(0) ?: d }", "L0133"),
        ("fun f(own h: H): Unit { see(q(0) ?: h.q) }", "L0132"),
        (
            "fun f(x: Q?, d: Q): Unit { val r = if (x == null) d else Q(1) }",
            "L0133",
        ),
    ] {
        assert_eq!(codes(function), [code], "{function}");
    }
}

/// 合法的移交、Copyable 右侧与只读取右侧内部字段都不受影响。
#[test]
fn delivered_and_copyable_fallbacks_stay_accepted() {
    for function in [
        "fun f(own d: Q): Q = q(0) ?: d",
        "fun f(own d: Q): Q { val r = q(0) ?: d; return r }",
        "fun f(own d: Q, k: Int): Unit { if (k == 0) { see(q(k) ?: d) } else { see(d) } }",
        "fun f(d: Int): Int { val r = n(0) ?: d; return r + d }",
        // 含类型参数的结果代入后可能是 Copyable，仍按读取检查。
        "class G<T>(val v: T?) { fun get(fallback: T): T = this.v ?: fallback }",
        "fun f(own h: H): Int { val r = n(0) ?: h.q.n; return r + h.q.n }",
    ] {
        assert_eq!(codes(function), Vec::<String>::new(), "{function}");
    }
}
