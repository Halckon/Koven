//! 同一调用中已保留的根（剩余分组 2）：前面的 Shared 实参与两阶段 Inout receiver（Guide 10）在后续
//! 操作数求值期间保持保留，宿主以只覆盖该操作数求值的隐藏共享借用表达；后续操作数中的移出、独占
//! 借用由内核在嵌套处判定（前端 L0135 同样标在嵌套处），读取与分支照常投影。期望值逐例经前端
//! （`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
class C(var count: Int) {\n\
    fun read(): Int = count\n\
    inout fun update(own next: Int): Unit {}\n\
}\n\
class H(val text: String, val value: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun consume(own c: C): Int = 1\n\
fun lookc(c: C): Int = 1\n\
fun bump(inout c: C): Int = 1\n\
fun inspect(text: String, own marker: Int): Int = marker\n\
fun two(a: Res, b: Int): Unit {}\n\
fun eatn(own r: Res): Int = 1\n\
fun bumpr(inout r: Res): Int = 1\n";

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
fn reserved_roots_follow_the_frontend() {
    for (function, expected) in [
        // 前端接受：保留期间的读取与操作数内分支。
        (
            "fun f() { var w = C(1); w.update(if (w.count > 0) lookc(w) else 2) }",
            None,
        ),
        (
            "fun f(own h: H, flag: Boolean) { val r = inspect(h.text, if (flag) { h.value } else { h.value }) }",
            None,
        ),
        (
            "fun f(own h: H, flag: Boolean, own r: Res) { val x = inspect(h.text, if (flag) { eat(r); 1 } else { h.value }) }",
            None,
        ),
        (
            "fun f(own r: Res, flag: Boolean) { two(r, if (flag) { r.n } else { 1 }) }",
            None,
        ),
        // 前端 L0135：保留期间移出或独占借用，标在嵌套处。
        (
            "fun f() { var w = C(1); w.update(consume(w)) }",
            Some(("LOAN_CONFLICT", 41)),
        ),
        (
            "fun f() { var w = C(1); w.update(bump(&w)) }",
            Some(("LOAN_CONFLICT", 38)),
        ),
        (
            "fun f() { var w = C(1); w.update(if (w.count > 0) consume(w) else 2) }",
            Some(("LOAN_CONFLICT", 58)),
        ),
        (
            "fun f(own r: Res, flag: Boolean) { two(r, if (flag) { eatn(r) } else { 1 }) }",
            Some(("LOAN_CONFLICT", 59)),
        ),
        (
            "fun f(own r: Res) { two(r, eatn(r)) }",
            Some(("LOAN_CONFLICT", 32)),
        ),
        (
            "fun f(own r: Res) { var q = r; two(q, bumpr(&q)) }",
            Some(("LOAN_CONFLICT", 44)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
