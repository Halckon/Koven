//! Copyable 值的借用局部（剩余分组 5）。未跟踪的 Copyable 根只在没有写入或独占借用时出现（否则会
//! 建跟踪槽，见 `copyable`），借用存续期间没有可冲突的访问，借用局部同样按未跟踪的 Copyable 值
//! 处理。Copyable 借用局部按值传递是复制，只是对借用的一次使用。期望值逐例经前端核对。
// 部分用例没有跟踪槽，不读取 `tracked`。
#[allow(dead_code)]
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "fun view(source: Int): borrow Int from source = source\n\
fun view2(other: Int, source: Int): borrow Int from source = source\n\
fun take(own n: Int) {}\n\
fun mutn(inout n: Int) {}\n\
class R(val n: Int)\n\
fun eat(own r: R) {}\n\
fun keep(r: R): borrow R from r = r\n\
class P(var n: Int)\n\
const val K: Int = 5\n\
fun runb(g: () -> Unit) {}\n";

/// 内核拒绝时返回码与相对 `fun f` 的偏移；投影报告范围外时返回 Err。
fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind(function).expect("测试函数");
    match project(&source, "f")?.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn borrows_of_copyable_values_follow_the_frontend() {
    for (function, expected) in [
        // 未跟踪的 Copyable 根（前端接受）。
        (
            "fun f() { val source = 7; borrow val item = view(source); take(item); take(source) }",
            None,
        ),
        (
            "fun f() { val other = 3; val source = 7; borrow val item = view2(other, source); take(item); take(source) }",
            None,
        ),
        (
            "fun f(n: Int) { borrow val item = view(n); take(item) }",
            None,
        ),
        (
            "fun f(own r: R) { val source = 7; borrow val item = view(source); eat(r); take(item); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 90)),
        ),
        (
            "fun f(own r: R) { val source = 7; borrow val item = view(source); borrow val i2 = view(item); take(i2); eat(r); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 116)),
        ),
        // 写入过的根已建跟踪槽：借用存续期间写入冲突（前端 L0135），借用局部按值传递是一次使用。
        (
            "fun f() { var source = 7; borrow val item = view(source); source = 8; take(item) }",
            Some(("LOAN_CONFLICT", 58)),
        ),
        (
            "fun f() { var source = 7; borrow val item = view(source); source += 1; take(item) }",
            Some(("LOAN_CONFLICT", 58)),
        ),
        (
            "fun f() { var source = 7; borrow val item = view(source); mutn(&source); take(item) }",
            Some(("LOAN_CONFLICT", 63)),
        ),
        (
            "fun f() { var source = 7; borrow val item = view(source); val g = { source = 8 }; g(); take(item) }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        (
            "fun f() { var p = P(1); borrow val item = view(p.n); p.n = 2; take(item) }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f() { val p = P(1); borrow val item = view(p.n); take(item) }",
            None,
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn passing_a_move_only_borrow_local_by_value_is_rejected_by_the_kernel() {
    // SPEC-1037：前端 L0133，移动专属借用局部按值交出由内核报 MOVE_BORROWED。
    let function = "fun f(own r: R) { borrow val b = keep(r); eat(b) }";
    assert_eq!(
        projected(function),
        Ok(Some(("MOVE_BORROWED", 46))),
        "{function}"
    );
}

#[test]
fn constant_roots_stay_out_of_scope() {
    // 前端 L0162：借用局部的来源必须是局部或形参，常量不是可借用的 place。
    for function in [
        "fun f() { borrow val item = view(K); take(item) }",
        "fun f(own r: R) { borrow val item = view2(7, K); eat(r) }",
        "fun f() { borrow val item = K }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn lambdas_capturing_copyable_borrow_locals_stay_out_of_scope() {
    // 前端 L0164：lambda 不能捕获借用局部（含以它为根的嵌套借用局部）。
    for function in [
        "fun f() { val source = 7; borrow val item = view(source); val g = { take(item) }; g() }",
        "fun f(n: Int) { borrow val item = view(n); runb({ take(item) }) }",
        "fun f() { val s = 7; borrow val item = view(s); borrow val j = view(item); runb({ take(j) }) }",
        "fun f() { val source = 7; borrow val item = view(source); val g = move { take(item) }; g() }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}
