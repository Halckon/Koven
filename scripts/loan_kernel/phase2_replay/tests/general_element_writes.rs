//! 顺序容器元素赋值 `container[i] = value`（剩余分组 5）。Guide 12 规定唯一的替换顺序：receiver
//! 求值一次 → index 求值一次 → 右值形成完整 owned 临时值 → 确认 receiver owner 仍有效且没有存续的
//! 冲突借用 → 替换。右值求值失败时，投影不再报告写入目标的权限错误。
//! 期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun eatl(own l: MutableList<Res>): Unit {}\n\
fun idx(own r: Res): Int = 0\n\
fun lkl(l: MutableList<Res>): Int = 0\n\
class H(var xs: MutableList<Res>)\n\
value class VH(var xs: MutableList<Res>, var n: Int)\n\
fun boom(): Nothing = boom()\n\
fun ni(x: Int, y: Int): Int = x\n";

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
fn element_assignment_replaces_through_the_receiver() {
    for (function, expected) in [
        ("fun f() { var xs = mutableListOf(1, 2); xs[0] = 10 }", None),
        ("fun f() { var xs = mutableListOf(1, 2); xs[0] += 1 }", None),
        (
            "fun f() { var a = Array<Int>(3, { _i -> 0 }); var i = 0; while (i < 3) { a[i] = i; i = i + 1 } }",
            None,
        ),
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); xs[0] = r; look(xs[0]) }",
            None,
        ),
        ("fun f(inout xs: MutableList<Int>) { xs[0] = 1 }", None),
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); xs[lkl(xs)] = r }",
            None,
        ),
        // 前端 L0131：右值被消费；receiver 已移出。
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); xs[0] = r; eat(r) }",
            Some(("MOVE_UNAVAILABLE", 67)),
        ),
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); xs[0] = if (true) r else Res(2); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 89)),
        ),
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); eatl(xs); xs[0] = r }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); val ys = xs; xs[0] = r }",
            Some(("LOAN_UNAVAILABLE", 65)),
        ),
        // 前端 L0131：下标先于右值求值，右值再用已移出的 `r`。
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); xs[idx(r)] = r }",
            Some(("MOVE_UNAVAILABLE", 65)),
        ),
        // 前端 L0135：遍历借用存续期间替换元素。
        (
            "fun f(own r: Res) { var xs = mutableListOf(Res(1)); for (y in xs) { xs[0] = Res(2) } }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        // 前端 L0134：Borrow 形参不是 mutable place（Guide 10）。
        (
            "fun f(xs: MutableList<Int>) { xs[0] = 1 }",
            Some(("LOAN_IMMUTABLE", 30)),
        ),
        ("fun f(own h: VH, own r: Res) { h.xs[0] = r }", None),
        (
            "fun f(own h: H, own r: Res) { for (x in h.xs) { h.xs[0] = Res(2) } }",
            Some(("LOAN_CONFLICT", 48)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn unproven_element_assignments_stay_out_of_scope() {
    for function in [
        // 跨块右值重访目标根时，无法保证分支内错误与写入点的首错次序。
        "fun f(c: Boolean, own r: Res) { var xs = mutableListOf(Res(1)); xs[0] = if (c) { eatl(xs); r } else r }",
        // 右值没有正常后继：前端在右值之后才检查冲突，于是接受（复审）。
        "fun f() { var xs = mutableListOf(1); for (y in xs) { xs[0] = return } }",
        "fun f(c: Boolean) { var xs = mutableListOf(1); for (y in xs) { xs[0] = if (c) { return } else { return } } }",
        "fun f(xs: MutableList<Int>) { xs[0] = return }",
        // 下标没有正常后继：同样不检查冲突（复审）。
        "fun f() { var xs = mutableListOf(1); for (y in xs) { xs[boom()] = 1 } }",
        "fun f() { var xs = mutableListOf(1); for (y in xs) { xs[return] = 1 } }",
        "fun f() { var xs = mutableListOf(1); for (y in xs) { xs[boom()] += 1 } }",
        "fun f(c: Boolean) { var xs = mutableListOf(1); for (y in xs) { xs[when { c -> return; else -> return }] = 1 } }",
        // 右值类型不是 Nothing、子表达式却总会离开（复审）。
        "fun f(c: Boolean) { var xs = mutableListOf(1); for (y in xs) { xs[0] = ni(boom(), 0) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(1); for (y in xs) { xs[0] = ni(return, 0) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(1); for (y in xs) { xs[0] += ni(boom(), 0) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (y in xs) { xs[0] = Res(ni(boom(), 0)) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); borrow val b = xs; xs[0] = Res(ni(return, 0)); look(b[0]) }",
        // 成员实参的下标同理（原有缺口，前端接受）。
        "fun f(own r: Res) { var xs = mutableListOf(Res(1)); look(xs[boom()]); eat(r); eat(r) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn mutable_elements_do_not_require_reassigning_the_root() {
    for function in [
        "fun f() { val xs = mutableListOf(1, 2); xs[0] = 10 }",
        "fun f() { val a = Array<Int>(3, { _i -> 0 }); a[0] = 1 }",
    ] {
        assert_eq!(projected(function), Ok(None), "{function}");
    }
}
