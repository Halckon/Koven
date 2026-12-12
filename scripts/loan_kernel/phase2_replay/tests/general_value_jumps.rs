//! 值位置的跳转与 Nothing 调用（剩余分组 4）。Guide 06：`return`、`break`、`continue` 是 `Nothing`
//! 类型的跳转表达式，可出现在值位置；Nothing 调用同样没有正常后继。外层调用已求值的 own 实参随
//! 跳转被取走。期望值逐例经前端（`analyze_basic_unit_ownership`）核对。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int) {\n\
    inout fun step(b: Int) {}\n\
    inout fun sto(own a: Res, b: Int) {}\n\
    inout fun stio(inout a: Res, b: Int) {}\n\
    inout fun stb(a: Res, b: Int) {}\n\
}\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun two(own a: Res, b: Int): Unit {}\n\
fun lk2(a: Res, b: Int): Unit {}\n\
fun stop(): Nothing = stop()\n\
fun stopr(own r: Res): Nothing = stop()\n\
fun io2(inout a: Res, b: Int): Unit {}\n\
fun stopi(inout r: Res): Nothing = stop()\n\
fun num(own r: Res): Int = 1\n\
fun numi(own a: Res, b: Int): Int = 1\n\
fun numl(a: Res, b: Int): Int = 1\n\
fun numo(inout a: Res, b: Int): Int = 1\n\
class Q(var n: Int) {\n\
    inout fun st3(a: Int, b: Int) {}\n\
}\n";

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
fn nothing_calls_in_value_positions_end_the_path() {
    for (function, expected) in [
        ("fun f(own r: Res) { val b = stop() == 1; eat(r) }", None),
        ("fun f(own r: Res) { two(r, stop()) }", None),
        ("fun f(own r: Res) { two(r, stop()); eat(r) }", None),
        ("fun f(own r: Res): Int = stop()", None),
        ("fun f(own r: Res): Int = stopr(r)", None),
        // Elvis 的 null 边以 Nothing 调用结束：汇合只来自非空边（复审）。
        (
            "fun f(own x: Res?) { val y = x ?: error(\"no\"); eat(y) }",
            None,
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: stopr(r); eat(r) }",
            None,
        ),
        (
            "fun f(own x: Res?, own r: Res) { val y = x ?: stopr(r); eat(y); eat(r); eat(r) }",
            Some(("MOVE_UNAVAILABLE", 76)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn jumps_in_value_positions_take_the_pending_arguments() {
    for (function, expected) in [
        ("fun f(own r: Res) { two(r, return) }", None),
        ("fun f(own r: Res) { lk2(r, return); eat(r) }", None),
        (
            "fun f(own r: Res, c: Boolean) { val u = if (return) 1 else 2; eat(r) }",
            None,
        ),
        // 前端 L0131：`break` 离开时外层调用已求值的 own 实参被取走，循环后再用。
        (
            "fun f(own r: Res): Int { while (true) { two(r, break) }; eat(r); return 1 }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn operands_evaluated_before_a_jump_are_still_checked() {
    // 跳转或 Nothing 调用离开时外层调用节点不再可达；此前已求值的 Borrow、Inout 与保留操作数仍须
    // 检查（前端逐个实参求值即检查）。原先只取走 own 实参，以下各例静默接受（复审）。
    for (function, expected) in [
        (
            "fun f(own r: Res) { eat(r); lk2(r, return) }",
            Some(("LOAN_UNAVAILABLE", 32)),
        ),
        (
            "fun f(own r: Res) { eat(r); lk2(r, stop()) }",
            Some(("LOAN_UNAVAILABLE", 32)),
        ),
        (
            "fun f(own r: Res, c: Boolean) { while (c) { eat(r); lk2(r, break) } }",
            Some(("LOAN_UNAVAILABLE", 56)),
        ),
        // 两臂都跳转的控制表达式（基线已有的同一缺口）。
        (
            "fun f(own r: Res) { eat(r); lk2(r, if (true) return else return) }",
            Some(("LOAN_UNAVAILABLE", 32)),
        ),
        // 前端 L0134：不可变根作 Inout 实参。
        (
            "fun f(own r: Res) { io2(&r, return) }",
            Some(("LOAN_IMMUTABLE", 24)),
        ),
        // 返回值在外层调用的已求值操作数仍被保留时求值（前端 L0135）。
        (
            "fun f(own r: Res): Int { lk2(r, return num(r)) }",
            Some(("LOAN_CONFLICT", 43)),
        ),
        // 本操作数的隐藏借用先于部分调用结束：冲突仍标在操作数内的 `&x`（前端 L0135）。
        (
            "fun f(own r: Res) { var x = r; x.step(stopi(&x)) }",
            Some(("LOAN_CONFLICT", 44)),
        ),
        // 下标赋值的 receiver 在右值之后才检查；`put` 调用则先检查 receiver（前端 L0134）。
        (
            "fun f(own r: Res) { val m = mutableMapOf<Int, Res>(); m[1] = return; eat(r) }",
            None,
        ),
        (
            "fun f(own r: Res) { val m = mutableMapOf<Int, Res>(); m.put(1, return) }",
            Some(("LOAN_IMMUTABLE", 54)),
        ),
        // 一条路径上提前结束的隐藏借用在其余路径照常关闭。
        (
            "fun f(own r: Res, c: Boolean) { lk2(r, if (c) { return } else 1); eat(r) }",
            None,
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn partial_calls_keep_outer_reservations_and_do_not_activate_receivers() {
    // 复审：帧由内向外处理，内层部分调用仍与外层的保留冲突（前端 L0135）；部分调用不激活两阶段
    // receiver（前端只在调用时检查激活冲突）；下标赋值晚检查的 receiver 在跳转前仍检查可用性。
    for (function, expected) in [
        (
            "fun f(own r: Res) { lk2(r, numi(r, return)) }",
            Some(("LOAN_CONFLICT", 32)),
        ),
        (
            "fun f(own r: Res) { lk2(r, numi(r, stop())) }",
            Some(("LOAN_CONFLICT", 32)),
        ),
        (
            "fun f(own r: Res, c: Boolean) { while (c) { lk2(r, numi(r, break)) } }",
            Some(("LOAN_CONFLICT", 56)),
        ),
        (
            "fun f(own r: Res) { lk2(r, numl(r, numi(r, return))) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
        (
            "fun f(own r: Res) { var x = r; x.step(numi(x, return)) }",
            Some(("LOAN_CONFLICT", 43)),
        ),
        (
            "fun f(own r: Res) { var x = r; x.step(numo(&x, return)) }",
            Some(("LOAN_CONFLICT", 43)),
        ),
        (
            "fun f(own r: Res, c: Boolean) { var q = Q(1); q.st3(q.n, return) }",
            None,
        ),
        // 两阶段 receiver 在实参求值期间保留：同根的 Own/Inout 实参冲突（前端 L0135），Shared 实参不冲突。
        (
            "fun f(own r: Res) { var x = r; x.sto(x, return) }",
            Some(("LOAN_CONFLICT", 37)),
        ),
        (
            "fun f(own r: Res) { var x = r; x.stio(&x, return) }",
            Some(("LOAN_CONFLICT", 38)),
        ),
        ("fun f(own r: Res) { var x = r; x.stb(x, return) }", None),
        (
            "fun f(own r: Res) { var m = mutableMapOf<Int, Res>(); m[1] = r; val k = m; m[2] = return }",
            Some(("LOAN_UNAVAILABLE", 75)),
        ),
    ] {
        assert_eq!(projected(function), Ok(expected), "{function}");
    }
}
