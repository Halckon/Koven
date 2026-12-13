//! 通用投影：postfix `?` 传播出口。`e?` 先求值 `e`；Err 路径与 `return` 相同（取走外层调用已求值的
//! own 实参、结束借用局部、离开全部作用域），Ok 路径以解包后的新值继续。期望值与固定前端
//! （`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project_with_standard;
use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::trace::{self, Disposition};

// `Result` 来自标准源码，按 CLI 的带标准源码编译单元分析。
const PRE: &str = "class R(val id: Int)\n\
class H(val r: R)\n\
fun take(own r: R) {}\n\
fun takeh(own h: H) {}\n\
fun look(r: R): Boolean = true\n\
fun two(own a: R, b: Int) {}\n\
fun num(n: Int): Result<Int, Int> = Result.Ok(n)\n\
fun view(h: H): borrow R from h = h.r\n\
fun takexs(own xs: List<R>) {}\n";

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection =
        project_with_standard(&source, "p.ko", "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn propagation_exits_like_a_return_on_the_error_path() {
    for (function, expected) in [
        (
            "fun f(own g: R): Result<Int, Int> { val k = num(1)?; take(g); return Result.Ok(k) }",
            None,
        ),
        (
            "fun f(own g: R): Result<Int, Int> { num(1)?; take(g); return Result.Ok(1) }",
            None,
        ),
        (
            "fun f(own g: R): Result<Int, Int> { val k = (num(1))?; take(g); return Result.Ok(k) }",
            None,
        ),
        // L0131 `g`：传播之后的移动照常检查，包括连续传播与条件移动之后。
        (
            "fun f(own g: R): Result<Int, Int> { take(g); val k = num(1)?; take(g); return Result.Ok(k) }",
            Some(("MOVE_UNAVAILABLE", 67)),
        ),
        (
            "fun f(own g: R): Result<Int, Int> { num(1)?; num(2)?; take(g); take(g); return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 68)),
        ),
        (
            "fun f(own g: R, c: Boolean): Result<Int, Int> { if (c) { take(g) }; val k = num(1)?; take(g); return Result.Ok(k) }",
            Some(("MOVE_UNAVAILABLE", 90)),
        ),
        // 外层调用已求值的 own 实参：Err 出口取走它，Ok 路径上调用完成后 `g` 已移入（L0131 `g`）。
        (
            "fun f(own g: R): Result<Int, Int> { two(g, num(1)?); return Result.Ok(1) }",
            None,
        ),
        (
            "fun f(own g: R): Result<Int, Int> { two(g, num(1)?); take(g); return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 58)),
        ),
        // 循环内的传播：Ok 路径回到循环头（L0131 `g`）；`break` 之后照常。
        (
            "fun f(own g: R, c: Boolean): Result<Int, Int> { while (c) { val k = num(1)?; take(g) }; return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 82)),
        ),
        (
            "fun f(own g: R, c: Boolean): Result<Int, Int> { while (c) { num(1)?; break }; take(g); return Result.Ok(1) }",
            None,
        ),
        // 借用局部跨越传播：`?` 使块非直线，借用持续到作用域结束（L0135 `h`）；Err 出口结束借用。
        (
            "fun f(own h: H): Result<Int, Int> { borrow val x = view(h); val k = num(1)?; look(x); return Result.Ok(k) }",
            None,
        ),
        (
            "fun f(own h: H): Result<Int, Int> { borrow val x = view(h); val k = num(1)?; look(x); takeh(h); return Result.Ok(k) }",
            Some(("LOAN_CONFLICT", 92)),
        ),
        (
            "fun f(own h: H): Result<Int, Int> { borrow val x = view(h); val k = num(1)?; takeh(h); look(x); return Result.Ok(k) }",
            Some(("LOAN_CONFLICT", 83)),
        ),
        // `?` 移出跟踪的 Result 局部（L0131 `r`）；若只当读取，内核会静默接受。
        (
            "fun f(own r: Result<Int, String>): Result<Int, String> { val k = r?; return r }",
            Some(("MOVE_UNAVAILABLE", 76)),
        ),
        (
            "fun f(own r: Result<Int, String>): Result<Int, String> { val k = (r)?; return r }",
            Some(("MOVE_UNAVAILABLE", 78)),
        ),
        (
            "fun f(own r: Result<Int, String>): Result<Int, String> { val k = r?; return Result.Ok(k) }",
            None,
        ),
        // 短路右操作数中的传播：Err 出口建在条件块里，汇合后 `g` 可能已移动（L0131 `g`）。
        (
            "fun f(own g: R, c: Boolean): Result<Int, Int> { if (c && num(1)? == 1) { take(g) }; take(g); return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 89)),
        ),
        // 循环条件与语句级 `if` 臂内的传播（L0131 `g`）。
        (
            "fun f(own g: R): Result<Int, Int> { while (num(1)? == 1) { take(g) }; return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        (
            "fun f(own g: R, c: Boolean): Result<Int, Int> { if (c) { num(1)?; take(g) }; take(g); return Result.Ok(1) }",
            Some(("MOVE_UNAVAILABLE", 82)),
        ),
        // 借用式 `for` 体内的传播：Err 出口结束 source 借用；体内移交 source 仍冲突（L0135 `xs`）。
        (
            "fun f(own xs: List<R>): Result<Int, Int> { for (e in xs) { num(1)? }; takexs(xs); return Result.Ok(1) }",
            None,
        ),
        (
            "fun f(own xs: List<R>): Result<Int, Int> { for (e in xs) { num(1)?; takexs(xs) }; return Result.Ok(1) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn propagating_a_borrowed_parameter_is_rejected_by_the_kernel() {
    // L0133 "r" @61（语料工具核对为同一主区间）：Borrow 形参是 Shared 根，`?` 消费它即移出。
    assert_eq!(
        judged(
            "fun f(r: Result<Int, String>): Result<Int, String> { val k = r?; return Result.Ok(k) }"
        ),
        Some(("MOVE_BORROWED", 61))
    );
}

#[test]
fn propagation_inside_a_control_arm_stays_out_of_scope() {
    // 控制表达式臂内的传播（前端接受）。
    let function = "fun f(own g: R, c: Boolean): Result<Int, Int> { val k = if (c) num(1)? else 2; take(g); return Result.Ok(k) }";
    let source = format!("{PRE}{function}\n");
    let error = project_with_standard(&source, "p.ko", "f").err();
    assert_eq!(error.as_deref(), Some("general: propagation exit"));
}

/// 每条返回路径上 `g`（第 0 个局部）的去向，按路径排序。
fn dispositions(function: &str) -> Vec<Vec<Disposition>> {
    // 清理轨迹只记录资源类型（带 `deinit`）的实例。
    let source = format!(
        "{PRE}class F(val id: Int) {{\n    deinit() {{}}\n}}\nfun takef(own f: F) {{}}\n\
fun twof(own a: F, b: Int) {{}}\n{function}\n"
    );
    let projection =
        project_with_standard(&source, "p.ko", "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    let paths = trace::all_returns(projection.single().unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("{e:?}"));
    paths
        .values()
        .map(|events| {
            events
                .iter()
                .filter(|event| event.owner == 0)
                .map(|event| event.disposition)
                .collect()
        })
        .collect()
}

#[test]
fn the_error_exit_is_a_separate_return_path() {
    // 判定只看之后的使用，Err 出口只增加一条返回路径，不改变拒绝；这里直接核对路径形状：
    // 没有出口时只剩一条路径，`g` 不会在出口处被回收。
    let mut paths = dispositions(
        "fun f(own g: F): Result<Int, Int> { val k = num(1)?; takef(g); return Result.Ok(k) }",
    );
    paths.sort_by_key(|events| format!("{events:?}"));
    assert_eq!(
        paths,
        vec![
            vec![Disposition::Own { argument: 0 }],
            vec![Disposition::Return]
        ]
    );
    // 外层调用已求值的 own 实参在 Err 出口已交给该调用的实参（部分调用，见 `abandon_pending`），与
    // 其他跳转相同，不再作为局部回收。
    let mut paths =
        dispositions("fun f(own g: F): Result<Int, Int> { twof(g, num(1)?); return Result.Ok(1) }");
    paths.sort_by_key(|events| format!("{events:?}"));
    assert_eq!(
        paths,
        vec![
            vec![Disposition::Own { argument: 0 }],
            vec![Disposition::Own { argument: 0 }]
        ]
    );
}
