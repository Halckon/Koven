//! 顺序容器元素实参。SPEC-1054 在同一调用内按逻辑索引区分直接名称根的元素。
//! 根的可用性、调用期间的共享借用及已有整根借用仍需检查。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(var n: Int)\n\
fun eatl(own l: MutableList<Res>): Unit {}\n\
fun mut(inout r: Res): Unit {}\n\
fun mut2(inout a: Res, inout b: Res): Unit {}\n\
fun mutl(inout a: Res, b: Res): Unit {}\n\
fun lkl(l: MutableList<Res>): Int = 0\n\
fun mutn(inout n: Int): Unit {}\n\
fun peek(r: Res): Unit {}\n\
fun mutni(inout n: Int, r: Res): Unit {}\n\
fun boom(): Nothing = boom()\n";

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
fn element_borrows_check_root_availability_and_active_loans() {
    for (function, expected) in [
        (
            "fun f() { var xs = mutableListOf(Res(1)); mut(&xs[0]) }",
            None,
        ),
        (
            "fun f() { var xs = mutableListOf(Res(1)); mut(&(xs[0])) }",
            None,
        ),
        ("fun f(inout xs: MutableList<Res>) { mut(&xs[0]) }", None),
        (
            "fun f() { var a = Array<Int>(3, { _i -> 0 }); mutn(&a[0]) }",
            None,
        ),
        (
            "fun f() { var xs = mutableListOf(Res(1)); mut(&xs[0]); eatl(xs) }",
            None,
        ),
        // 前端 L0134：Borrow 形参不是 mutable place。
        (
            "fun f(xs: MutableList<Res>) { mut(&xs[0]) }",
            Some(("LOAN_IMMUTABLE", 34)),
        ),
        // 前端 L0135：遍历借用存续期间独占借用元素。
        (
            "fun f() { var xs = mutableListOf(Res(1)); for (y in xs) { mut(&xs[0]) } }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // 前端 L0131 标在 `xs`（@60），可用性检查点放在实参名称处（SPEC-0976）。
        (
            "fun f() { var xs = mutableListOf(Res(1)); val ys = xs; mut(&xs[0]) }",
            Some(("LOAN_UNAVAILABLE", 60)),
        ),
        // 括号包住的根：L0131 标在括号内的根名 `xs`（@61），不是 `(`（复审 SPEC-0976）。
        (
            "fun f() { var xs = mutableListOf(Res(1)); val ys = xs; mut(&(xs)[0]) }",
            Some(("LOAN_UNAVAILABLE", 61)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn unproven_element_borrows_stay_out_of_scope() {
    for function in [
        // 下标触及跟踪值，求值顺序未建模。
        "fun f() { var xs = mutableListOf(Res(1)); mut(&xs[lkl(xs)]) }",
        // 下标没有正常后继（Nothing 调用、各臂都跳转）：前端不再检查冲突与之后的移出（复审）。
        "fun f() { var xs = mutableListOf(Res(1)); for (y in xs) { mut(&xs[boom()]) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (y in xs) { mut(&xs[when { c -> boom(); else -> boom() }]) } }",
        "fun f(c: Boolean) { var a = Array<Int>(1, { _i -> 0 }); for (y in a) { mutn(&a[boom()]) } }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn copyable_tracked_index_is_projected_unless_exclusively_reserved() {
    assert_eq!(
        projected(
            "fun f() { var xs = mutableListOf(Res(1)); var i = 0; while (i < xs.size) { peek(xs[i]); mut(&xs[i]); i = i + 1 } }"
        ),
        Ok(None)
    );
    assert!(
        projected("fun f() { var xs = mutableListOf(Res(1)); var i = 0; mutni(&i, xs[i]) }")
            .is_err()
    );
}

#[test]
fn same_call_uses_logical_indices_even_on_immutable_bindings() {
    for (call, rejection) in [
        ("mut2(&xs[0], &xs[1])", None),
        ("mutl(&xs[0], xs[1])", None),
        ("mut2(&xs[0], &xs[0])", Some("&")),
        ("mut2(&xs[1], &(xs)[(+0x1)])", Some("&")),
        ("mut2(&xs[0], &xs[i])", Some("&")),
        ("mutl(&xs[1], xs[1])", Some("xs[1]")),
    ] {
        let source =
            format!("{PRE}fun f(i: Int) {{ val xs = mutableListOf(Res(1), Res(2)); {call} }}");
        let projection = project(&source, "f").unwrap_or_else(|e| panic!("{call}: {e}"));
        assert!(projection.tracked > 0);
        match (projection.check(), rejection) {
            (Ok(()), None) => {}
            (
                Err(Failure::Reject {
                    code: "LOAN_CONFLICT",
                    span,
                    ..
                }),
                Some(at),
            ) => {
                assert_eq!(span.start, source.rfind(at).unwrap(), "{call}");
                assert_eq!(&source[span.start..span.end], at, "{call}");
            }
            (actual, _) => panic!("{call}: {actual:?}"),
        }
    }
}

#[test]
fn the_field_read_occurs_at_the_closing_bracket_after_the_parent_handoff() {
    use lang_frontend_kernel::ownership::{check_flow_in_loop_order, unique_prior_move};

    let source = "class H(val xs: Array<Int>)\nfun pick(own h: H): Int = 0\n\
                  fun f(own holder: H) { ((holder.xs))[pick(holder) ] }";
    let projection = project(source, "f").unwrap();
    let input = projection.single().unwrap();
    let prior = unique_prior_move(input).unwrap().unwrap();
    assert_eq!(prior.start, source.rfind("holder").unwrap());
    assert_eq!(&source[prior.start..prior.end], "holder");
    for (verdict, expected) in [
        (check_flow_in_loop_order(input, &[], &[]), "]"),
        (projection.check(), "((holder.xs))[pick(holder) ]"),
    ] {
        let Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            span,
            ..
        }) = verdict
        else {
            panic!("缺少交付父对象后的读取错误：{verdict:?}");
        };
        assert_eq!(&source[span.start..span.end], expected);
    }
}

#[test]
fn the_direct_element_read_occurs_at_the_closing_bracket_after_the_root_handoff() {
    use lang_frontend_kernel::ownership::{check_flow_in_loop_order, unique_prior_move};

    let source = "fun pick(own xs: Array<Int>): Int = 0\n\
                  fun f(own xs: Array<Int>) { ((xs))[pick(xs) ] }";
    let projection = project(source, "f").unwrap();
    let input = projection.single().unwrap();
    let prior = unique_prior_move(input).unwrap().unwrap();
    assert_eq!(prior.start, source.rfind("xs").unwrap());
    assert_eq!(&source[prior.start..prior.end], "xs");
    for (verdict, expected) in [
        (check_flow_in_loop_order(input, &[], &[]), "]"),
        (projection.check(), "((xs))[pick(xs) ]"),
    ] {
        let Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            span,
            ..
        }) = verdict
        else {
            panic!("缺少交付直接根后的读取错误：{verdict:?}");
        };
        assert_eq!(&source[span.start..span.end], expected);
    }
}
