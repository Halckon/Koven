//! 通用投影：Copyable 局部（字段级 place 提案 K4）。出现在独占位置（`&` 实参、用户方法的 Inout
//! receiver）的 Copyable 局部与形参建跟踪槽，其所有用法按跟踪槽投影：复制（Own 实参、`val m = n`、
//! 返回）是瞬时读取，只与同一调用中已生效的独占借用冲突；共享借用持续到调用结束；独占借用按可写性
//! 判定。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f`
//! 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "value class V(var a: Int) {\n    inout fun shift() {}\n}\n\
value class Outer(var inner: V)\n\
fun bump(inout n: Int) {}\n\
fun take(own n: Int) {}\n\
fun look(n: Int) {}\n\
fun inown(inout a: Int, own b: Int) {}\n\
fun ownin(own a: Int, inout b: Int) {}\n\
fun valin(b: Int, inout a: Int) {}\n\
fun two(inout a: Int, inout b: Int) {}\n";

/// 内核结论（拒绝码与相对 `fun f` 的偏移，None 为接受）与跟踪槽数。
type Projected = (Option<(&'static str, usize)>, usize);

fn projected(function: &str) -> Result<Projected, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    let verdict = match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    };
    Ok((verdict, projection.tracked))
}

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let (verdict, tracked) = projected(function).unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(tracked > 0, "{function}");
    verdict
}

#[test]
fn exclusive_borrows_of_copyable_locals_follow_writability() {
    for (function, expected) in [
        ("fun f() { var n = 1; bump(&n) }", None),
        ("fun f(inout x: Int) { bump(&x) }", None),
        ("fun f() { var n = 1; var m = 2; two(&n, &m) }", None),
        ("fun f() { var v = V(1); v.shift() }", None),
        // L0134 `&`：`val`、Borrow（省略模式）与 Own 形参不可写。
        (
            "fun f() { val n = 1; bump(&n) }",
            Some(("LOAN_IMMUTABLE", 26)),
        ),
        ("fun f(x: Int) { bump(&x) }", Some(("LOAN_IMMUTABLE", 21))),
        (
            "fun f(own x: Int) { bump(&x) }",
            Some(("LOAN_IMMUTABLE", 25)),
        ),
        // L0134 `v`：内联 value 的 Inout receiver。
        (
            "fun f() { val v = V(1); v.shift() }",
            Some(("LOAN_IMMUTABLE", 24)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }

    // 括号包裹的 Inout 实参/receiver 与嵌套字段 Inout receiver 仍由调用投影保守退回范围外。
    for function in [
        "fun f() { val n = 1; bump(&(n)) }",
        "fun f() { val v = V(1); (v).shift() }",
        "fun f() { val o = Outer(V(1)); o.inner.shift() }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn a_copy_conflicts_only_with_an_exclusive_borrow_already_in_effect() {
    for (function, expected) in [
        // 复制在独占借用之前。
        ("fun f() { var n = 1; ownin(n, &n) }", None),
        // L0135 `n`：独占借用之后的复制。
        (
            "fun f() { var n = 1; inown(&n, n) }",
            Some(("LOAN_CONFLICT", 31)),
        ),
        // L0135 `&`：共享借用持续到调用结束；两个独占借用。
        (
            "fun f() { var n = 1; valin(n, &n) }",
            Some(("LOAN_CONFLICT", 30)),
        ),
        (
            "fun f() { var n = 1; two(&n, &n) }",
            Some(("LOAN_CONFLICT", 29)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn copies_leave_a_copyable_local_available() {
    for function in [
        "fun f() { var n = 1; bump(&n); take(n); look(n); bump(&n) }",
        "fun f() { var n = 1; val m = n; bump(&n); take(m) }",
        "fun f() { var n = 1; val xs = listOf(n, n); bump(&n) }",
        "fun f() { var n = 1; n = 2; n += 1; bump(&n) }",
        "fun f(c: Boolean) { var n = 1; if (c) { bump(&n) } else { take(n) }; take(n) }",
        "fun f() { var n = 1; while (n < 3) { bump(&n) } }",
        "fun f(): Int { var n = 1; bump(&n); return n }",
        // 从 Inout 形参复制不是移出。
        "fun f(inout x: Int) { take(x); bump(&x); look(x) }",
    ] {
        assert_eq!(judged(function), None, "{function}");
    }
}

#[test]
fn a_borrow_local_on_a_tracked_copyable_local_blocks_exclusive_borrows() {
    // L0135 `&`：借用局部持有期间独占借用其根。
    assert_eq!(
        judged("fun f() { var n = 1; borrow val x = n; bump(&n); look(x) }"),
        Some(("LOAN_CONFLICT", 44))
    );
}

#[test]
fn unprojectable_uses_of_a_tracked_copyable_local_stay_out_of_scope() {
    for (function, reason) in [
        // 前端 L0135 `&`。Copyable 值原先不跟踪，lambda 体内的 `&n` 未经检查、被宿主接受；建槽后
        // 按体内对捕获的独占借用报告范围外（闭包捕获 L3b 的写入闸门）。
        (
            "fun f() { var n = 1; val g = { bump(&n) }; g() }",
            "lambda writes outside its body",
        ),
        // 前端 L0135 `n`：实参表达式读取同一调用已独占的根。
        (
            "fun f() { var n = 1; inown(&n, n + 1) }",
            "operand touches a root reserved by the same call",
        ),
    ] {
        let error = projected(function).expect_err(function);
        assert!(error.contains(reason), "{function}: {error}");
    }
}

#[test]
fn lambdas_that_borrow_exclusively_or_capture_a_var_local_stay_out_of_scope() {
    // lambda 体不逐项投影。新上下文复审发现主干上的三处静默丢失：体内只涉及 Copyable 值的借用错误
    // 被整体跳过；共享捕获 `var` Copyable 局部后在闭包存活期间写入它，宿主看不到捕获（写入是赋值
    // 目标，K5 起该局部建槽，按跟踪值的捕获报告范围外）。
    // 闭包捕获 L3 起 lambda 体单独投影，体内只涉及自身局部的借用错误由体的输入判定：前端 L0135、
    // L0134 `&`。
    assert_eq!(
        judged("fun f() { val g = { var n = 1; two(&n, &n) }; g() }"),
        Some(("LOAN_CONFLICT", 39))
    );
    assert_eq!(
        judged("fun f() { val g = { val n = 1; bump(&n) }; g() }"),
        Some(("LOAN_IMMUTABLE", 36))
    );
    // 前端 L0135 `n`：闭包捕获 L2 起闭包局部持有共享捕获，写入与之冲突。
    assert_eq!(
        judged("fun f() { var n = 1; val g = { look(n) }; n = 3; g() }"),
        Some(("LOAN_CONFLICT", 42))
    );
    // 只读取 `val` 局部的 lambda 照常投影（前端接受）。
    assert_eq!(
        projected("fun f() { val n = 1; val g = { look(n) }; g() }")
            .expect("范围内")
            .0,
        None
    );
}

#[test]
fn nested_fields_and_grouped_exclusive_places_track_their_copyable_root() {
    for (function, expected) in [
        ("fun f() { var o = Outer(V(1)); o.inner.a = 2 }", None),
        (
            "fun f() { val o = Outer(V(1)); o.inner.a = 2 }",
            Some(("LOAN_IMMUTABLE", 31)),
        ),
        (
            "fun f(o: Outer) { o.inner.a = 2 }",
            Some(("LOAN_IMMUTABLE", 18)),
        ),
        (
            "fun f() { var o = Outer(V(1)); borrow val p = o.inner; o.inner.a = 2; look(p.a) }",
            Some(("LOAN_CONFLICT", 55)),
        ),
        (
            "fun f() { var o = Outer(V(1)); val g = { look(o.inner.a) }; o.inner.a = 2; g() }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        ("fun f() { var v = V(1); bump(&v.a) }", None),
        (
            "fun f() { val v = V(1); bump(&v.a) }",
            Some(("LOAN_IMMUTABLE", 29)),
        ),
        (
            "fun f() { var v = V(1); two(&v.a, &v.a) }",
            Some(("LOAN_CONFLICT", 34)),
        ),
        (
            "fun f() { var v = V(1); borrow val p = v.a; bump(&v.a); look(p) }",
            Some(("LOAN_CONFLICT", 49)),
        ),
        (
            "fun f() { val o = Outer(V(1)); (o.inner).a = 2 }",
            Some(("LOAN_IMMUTABLE", 31)),
        ),
        ("fun f() { var o = Outer(V(1)); (o.inner).a = 2 }", None),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
