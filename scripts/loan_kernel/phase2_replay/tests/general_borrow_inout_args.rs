//! 通用投影：借用局部的初值调用带非来源的 Inout 实参（`borrow val item = view(source, &other)`）。
//! Inout 实参的独占借用只持续到调用结束，借用局部只持有 `from` 来源；同一调用内来源与 Inout
//! 实参重叠、Inout 实参不可变或已移出时由内核的调用检查拒绝。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
//! 已移出时内核指向 `&`、前端指向名称，与普通调用相同（相差一个字节）。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "fun view(source: String, inout other: String): borrow String from source = source\n\
fun view2(inout other: String, source: String): borrow String from source = source\n\
fun consume(own source: String) { println(source) }\n";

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
fn a_non_source_inout_argument_is_released_when_the_call_returns() {
    for (function, expected) in [
        // 编译器夹具 `mixed_borrow/non_source_inout*.ko`：借用局部存活期间替换、移交 `other`。
        (
            "fun f() { val source = \"kept\".clone(); var other = \"other\".clone(); borrow val item = view(source, &other); other = \"changed\".clone(); println(item); consume(other); consume(source) }",
            None,
        ),
        (
            "fun f() { var other = \"other\".clone(); val source = \"kept\".clone(); borrow val item = view2(&other, source); consume(other); println(item); consume(source) }",
            None,
        ),
        (
            "fun f() { val source = \"kept\".clone(); var other = \"other\".clone(); borrow val item = view(source, &other); consume(source) }",
            None,
        ),
        // 来源仍被借用局部持有（L0135 `source`）。
        (
            "fun f() { val source = \"kept\".clone(); var other = \"other\".clone(); borrow val item = view(source, &other); consume(source); println(item); consume(other) }",
            Some(("LOAN_CONFLICT", 116)),
        ),
        // 同一调用内来源与 Inout 实参是同一根（L0135 `&` / `s`）。
        (
            "fun f() { var s = \"kept\".clone(); borrow val item = view(s, &s); println(item) }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        (
            "fun f() { var s = \"kept\".clone(); borrow val item = view2(&s, s); println(item) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // Inout 实参不可变（L0134 `&`）或已移出（L0131 `other`）。
        (
            "fun f() { val source = \"kept\".clone(); val other = \"other\".clone(); borrow val item = view(source, &other); println(item) }",
            Some(("LOAN_IMMUTABLE", 99)),
        ),
        (
            "fun f() { val source = \"kept\".clone(); var other = \"other\".clone(); consume(other); borrow val item = view(source, &other); println(item) }",
            Some(("LOAN_UNAVAILABLE", 116)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_moved_root_passed_inout_is_reported_at_its_name() {
    // 前端在实参名称处先报 L0131，不可变（L0134）与冲突（L0135）才标在 `&`。随机差分（SPEC-0976）
    // 发现最简单的 `consume(s); &s` 此前主区间不同。
    for (function, expected) in [
        (
            "fun f() { var s = \"kept\".clone(); consume(s); val o = \"o\".clone(); borrow val item = view(o, &s); println(item) }",
            Some(("LOAN_UNAVAILABLE", 94)),
        ),
        // 不可变且已移出：前端仍先报 L0131（名称处）。
        (
            "fun f() { val s = \"kept\".clone(); consume(s); val o = \"o\".clone(); borrow val item = view(o, &s); println(item) }",
            Some(("LOAN_UNAVAILABLE", 94)),
        ),
        // 可用但不可变：L0134 仍在 `&`（@81）。
        (
            "fun f() { val s = \"kept\".clone(); val o = \"o\".clone(); borrow val item = view(o, &s); println(item) }",
            Some(("LOAN_IMMUTABLE", 81)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
