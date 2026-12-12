//! 通用投影：同一调用中，后续操作数再次触及前面已共享保留的根（`observe(view(s), view(s))`）。
//! 投影在外层调用之前发出后续操作数的嵌套操作，求值顺序被调换；只有前面对该根的保留都是 Shared、
//! 且后续操作数对它只作 Shared 实参时，调换不改变判定，照常投影；其余报告范围外。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "fun view(source: String): borrow String from source = source\n\
fun observe(left: String, right: String) { println(left); println(right) }\n\
fun count(item: String): Int { println(item); return 1 }\n\
fun pair(item: String, own n: Int) { println(item) }\n\
fun size(source: String): Int { return 7 }\n\
fun obs2(source: String, n: Int) { println(source) }\n\
fun consume(own source: String) { println(source) }\n\
fun eat(own source: String): Int { return 1 }\n\
fun poke(inout source: String): Int { return 1 }\n\
fun keep(source: String, other: String): Int = 1\n\
fun eatn(own s: String, n: Int) {}\n\
fun pokn(inout s: String, n: Int) {}\n";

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
fn later_shared_uses_of_a_shared_reserved_root_are_projected() {
    for (function, expected) in [
        // 编译器夹具 `nested_borrow/{same_root_outer,different_outer_lifetimes,outer_later_operand_reads_root}.ko`。
        (
            "fun f() { val source = \"kept\".clone(); observe(view(source), view(source)); consume(source) }",
            None,
        ),
        (
            "fun f() { val source = \"kept\".clone(); pair(view(source), count(view(source))); consume(source) }",
            None,
        ),
        (
            "fun f() { val source = \"kept\".clone(); obs2(view(source), size(source)); consume(source) }",
            None,
        ),
        (
            "fun f() { val source = \"kept\".clone(); obs2(source, size(source)); consume(source) }",
            None,
        ),
        (
            "fun f() { val source = \"kept\".clone(); val o = \"o\".clone(); obs2(view(source), keep(o, source)); consume(source); consume(o) }",
            None,
        ),
        // 调用之后的移动照常检查（L0131 `source`）。
        (
            "fun f() { val source = \"kept\".clone(); observe(view(source), view(source)); consume(source); consume(source) }",
            Some(("MOVE_UNAVAILABLE", 101)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn other_accesses_to_a_reserved_root_conflict_where_the_frontend_reports() {
    // 后续操作数求值期间以隐藏共享借用保持保留：移出或独占借用已共享保留的根（含分支内）由内核在
    // 嵌套处判定，与前端 L0135 同处。
    for (function, at) in [
        (
            "fun f() { val source = \"kept\".clone(); obs2(view(source), eat(source)) }",
            62,
        ),
        (
            "fun f() { var source = \"kept\".clone(); obs2(view(source), poke(&source)); consume(source) }",
            63,
        ),
        (
            "fun f() { var source = \"kept\".clone(); obs2(source, poke(&source)) }",
            57,
        ),
        (
            "fun f() { val source = \"kept\".clone(); obs2(source, eat(source)) }",
            56,
        ),
        (
            "fun f(c: Boolean) { var s = \"kept\".clone(); obs2(s, if (c) poke(&s) else 2); consume(s) }",
            64,
        ),
        (
            "fun f(c: Boolean) { val s = \"kept\".clone(); obs2(s, if (c) eat(s) else 2) }",
            63,
        ),
    ] {
        assert_eq!(judged(function), Some(("LOAN_CONFLICT", at)), "{function}");
    }
}

#[test]
fn accesses_after_an_own_or_inout_reservation_stay_out_of_scope() {
    for function in [
        // 同一根先 Shared、后 Own 保留，后续操作数再触及（L0135）。
        "fun g3(a: String, own b: String, n: Int) {}\nfun f() { val s = \"kept\".clone(); g3(view(s), s, size(s)) }",
        // 前面的保留是 Own 或 Inout，后续操作数只读（L0131、L0135）。
        "fun f() { val source = \"kept\".clone(); eatn(source, size(source)) }",
        "fun f() { var source = \"kept\".clone(); pokn(&source, size(source)) }",
    ] {
        let error = project(&format!("{PRE}{function}\n"), "f").err();
        assert_eq!(
            error.as_deref(),
            Some("general: operand touches a root reserved by the same call"),
            "{function}"
        );
    }
}
