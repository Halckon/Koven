//! 顺序容器元素的独占借用实参 `&container[i]`（剩余分组 5）。Guide 12：`mutate(&container[i])`
//! 对 Array 与 MutableList 合法，元素 place 绑定到 receiver 有效期。投影成容器根的 Inout 借用。
//! 同一调用中同根的多个元素按逻辑索引区分（前端接受 `mut2(&xs[0], &xs[1])`），根级模型无法表达，
//! 报告范围外。期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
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
fn element_borrows_take_the_container_exclusively() {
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
fn element_borrows_beyond_the_root_model_stay_out_of_scope() {
    for function in [
        // 前端接受 `val` 局部的元素独占借用，Guide 10 的 mutable place 只含 `var` 与 Inout 根。
        "fun f() { val xs = mutableListOf(Res(1)); mut(&xs[0]) }",
        // 同一调用中同根的其他实参：前端按逻辑索引区分元素。
        "fun f() { var xs = mutableListOf(Res(1)); mut2(&xs[0], &xs[1]) }",
        "fun f() { var xs = mutableListOf(Res(1)); mut2(&xs[0], &xs[0]) }",
        "fun f() { var xs = mutableListOf(Res(1)); mutl(&xs[0], xs[1]) }",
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
        projected("fun f() { var xs = mutableListOf(Res(1)); var i = 0; mutni(&i, xs[i]) }").is_err()
    );
}
