//! 通用投影：闭包捕获 L3（闭包捕获提案 §3）。lambda 体作为独立的 callable 投影成单独的内核输入：
//! lambda 形参按函数类型的形参模式建槽，`return` 退出最近的 lambda，末尾表达式是结果值；嵌套
//! lambda 在体的投影中按 L1、L2 处理（Guide 07：从紧邻的外层环境捕获）。期望值与同一单元上的前端
//! `analyze_basic_unit_ownership` 逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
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
fun bump(inout r: Res): Unit {}\n\
fun run(f: () -> Unit): Unit { f() }\n\
fun runi(f: () -> Int): Int = f()\n\
fun apply(f: (Int) -> Unit, x: Int): Unit { f(x) }\n\
fun pi(x: Int): Unit {}\n\
fun keepm(own f: move () -> Unit): Unit {}\n\
class Box2(var a: Res, var n: Int)\n\
fun bumpi(inout x: Int): Unit {}\n\
fun applyr(f: (Res) -> Unit): Unit {}\n\
fun applyo(f: (own Res) -> Unit): Unit {}\n\
fun applyi(f: (inout Res) -> Unit): Unit {}\n\
fun runr(f: () -> Res): Unit {}\n\
fun nope(): Nothing { loop { } }\n\
fun ib(inout r: Res, f: () -> Unit): Unit { f() }\n\
fun view(r: Res): borrow Res from r = r\n";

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

fn judged(cases: &[(&str, Option<(&'static str, usize)>)]) {
    for (function, expected) in cases {
        assert_eq!(projected(function), Ok(*expected), "{function}");
    }
}

#[test]
fn a_lambda_body_owns_its_locals() {
    judged(&[
        ("fun f() { run({ val q = Res(2); eat(q) }) }", None),
        ("fun f() { run({ val q = Res(2); look(q); eat(q) }) }", None),
        (
            "fun f() { run({ var q = Res(2); bump(&q); eat(q) }) }",
            None,
        ),
        ("fun f() { run({ var n = 1; bumpi(&n) }) }", None),
        ("fun f() { run({ var m = 0; m = m + 1 }) }", None),
        // 外层与体各自判定。
        (
            "fun f() { val h = Res(1); run({ val q = Res(2); eat(q) }); look(h); eat(h) }",
            None,
        ),
        // L0131：体内重复移出，或移出后读取；L0134：独占借用不可变局部。
        (
            "fun f() { run({ val q = Res(2); eat(q); eat(q) }) }",
            Some(("MOVE_UNAVAILABLE", 44)),
        ),
        (
            "fun f() { run({ val q = Res(2); eat(q); look(q) }) }",
            Some(("LOAN_UNAVAILABLE", 45)),
        ),
        (
            "fun f() { run({ val q = Res(2); bump(&q) }) }",
            Some(("LOAN_IMMUTABLE", 37)),
        ),
        (
            "fun f() { val g = { val q = Res(2); eat(q); eat(q) }; g() }",
            Some(("MOVE_UNAVAILABLE", 48)),
        ),
        (
            "fun f() { run({ val q = Res(2); for (i in 0..2) { eat(q) } }) }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
        // 外层的拒绝不受体的影响；同名的体内局部是另一个符号。
        (
            "fun f() { val h = Res(1); eat(h); run({ val q = Res(2); eat(q) }); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 71)),
        ),
        (
            "fun f() { val h = Res(1); run({ val h = Res(2); eat(h); eat(h) }); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 60)),
        ),
    ]);
}

#[test]
fn lambda_parameters_follow_the_function_type_modes() {
    judged(&[
        ("fun f() { applyr({ r -> look(r) }) }", None),
        ("fun f() { applyr { look(it) } }", None),
        ("fun f() { applyo({ r -> eat(r) }) }", None),
        ("fun f() { applyi({ r -> bump(&r) }) }", None),
        // L0133：移出 Borrow 形参（含隐式 `it`）；L0134：独占借用 Borrow 形参；L0131。
        (
            "fun f() { applyr({ r -> eat(r) }) }",
            Some(("MOVE_BORROWED", 28)),
        ),
        (
            "fun f() { applyr { eat(it) } }",
            Some(("MOVE_BORROWED", 23)),
        ),
        (
            "fun f() { applyr({ r -> bump(&r) }) }",
            Some(("LOAN_IMMUTABLE", 29)),
        ),
        (
            "fun f() { applyo({ r -> eat(r); eat(r) }) }",
            Some(("MOVE_UNAVAILABLE", 36)),
        ),
    ]);
}

#[test]
fn return_exits_the_lambda_and_the_tail_is_its_result() {
    judged(&[
        (
            "fun f() { run({ val q = Res(2); if (true) { eat(q); return }; eat(q) }) }",
            None,
        ),
        (
            "fun f() { val k = runi { val q = Res(2); if (true) { eat(q); return 1 }; eat(q); 2 } }",
            None,
        ),
        ("fun f() { runr({ val q = Res(2); q }) }", None),
        // L0131：结果值是已移出的局部。
        (
            "fun f() { runr({ val q = Res(2); eat(q); q }) }",
            Some(("MOVE_UNAVAILABLE", 41)),
        ),
    ]);
}

#[test]
fn nested_lambdas_capture_from_the_enclosing_body() {
    judged(&[
        (
            "fun f() { run({ val q = Res(2); run({ look(q) }); eat(q) }) }",
            None,
        ),
        (
            "fun f() { run({ val q = Res(2); val a = { look(q) }; a(); eat(q) }) }",
            None,
        ),
        (
            "fun f() { run({ var n = 1; run({ n = n + 1 }); pi(n) }) }",
            None,
        ),
        ("fun f() { applyo { r -> run({ look(r) }); eat(r) } }", None),
        // L0135：闭包局部存活期间移出或读取其捕获；L0131：move 闭包移走后再用。
        (
            "fun f() { run({ val q = Res(2); val a = { look(q) }; eat(q); a() }) }",
            Some(("LOAN_CONFLICT", 57)),
        ),
        (
            "fun f() { run({ var n = 1; val a = { n = n + 1 }; pi(n); a() }) }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f() { applyo { r -> val a = { look(r) }; eat(r); a() } }",
            Some(("LOAN_CONFLICT", 49)),
        ),
        (
            "fun f() { run({ val q = Res(2); keepm(move { look(q) }); eat(q) }) }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
        (
            "fun f() { run({ run({ val q = Res(2); eat(q); eat(q) }) }) }",
            Some(("MOVE_UNAVAILABLE", 50)),
        ),
    ]);
}

#[test]
fn a_captured_lambda_body_binds_its_captures() {
    // 闭包捕获 L3b：共享捕获在体内是只读借用（移出即 L0133），move 捕获归体所有。
    judged(&[
        ("fun f() { val h = Res(1); run({ look(h) }); eat(h) }", None),
        (
            "fun f() { val h = Res(1); run({ val q = Res(2); eat(q); look(h) }); eat(h) }",
            None,
        ),
        (
            "fun f() { val h = Res(1); run({ eat(h) }) }",
            Some(("MOVE_BORROWED", 36)),
        ),
        (
            "fun f() { val h = Res(1); run({ val q = h; look(q) }) }",
            Some(("MOVE_BORROWED", 40)),
        ),
        (
            "fun f() { val h = Res(1); val a = { eat(h) }; a() }",
            Some(("MOVE_BORROWED", 40)),
        ),
        // 体内自己的局部照常判定（L0131）。
        (
            "fun f() { val h = Res(1); run({ val q = Res(2); eat(q); eat(q); look(h) }) }",
            Some(("MOVE_UNAVAILABLE", 60)),
        ),
        ("fun f() { val h = Res(1); keepm(move { look(h) }) }", None),
        // SPEC-1040：mutating 捕获只作直接赋值目标，体内对它的独占借用由内核报 IMMUTABLE_CAPTURE（前端 L0135）。
        (
            "fun f() { var x = 0; run({ x = 1; bumpi(&x) }) }",
            Some(("IMMUTABLE_CAPTURE", 40)),
        ),
    ]);
    // move closure 体内移出移动专属捕获：Guide 未作规定（前端报 L0133，待查），报告范围外；对其他捕获的独占
    // 使用仅在明确跟踪其来源时投影。
    for function in [
        "fun f() { val h = Res(1); keepm(move { eat(h) }) }",
        // move 捕获作内建 Inout receiver：前端接受 `var` 来源（与 Guide 07 move 捕获是快照的说法
        // 待查），体内按不可变局部建槽会更严，报告范围外（复审 L3b）。
        "fun f() { var xs = MutableList<Int>(); keepm(move { xs.add(1) }) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn the_first_rejection_across_inputs_is_reported() {
    // 外层与体都拒绝时，前端按源码次序报告，主区间取最靠前者（L0131）。
    judged(&[
        (
            "fun f() { val h = Res(1); eat(h); run({ val q = Res(2); eat(q); eat(q) }); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 68)),
        ),
        (
            "fun f() { val h = Res(1); eat(h); eat(h); run({ val q = Res(2); eat(q); eat(q) }) }",
            Some(("MOVE_UNAVAILABLE", 38)),
        ),
    ]);
}

#[test]
fn unreachable_lambdas_are_not_judged() {
    // 前端不检查不可达代码，lambda 没有形成；体的输入只在形成处可达时并入（复审 L3a）。可达的
    // 同一 lambda 仍判定（L0131）。
    judged(&[
        (
            "fun f() { val h = Res(0); eat(h); return; run({ val q = Res(1); eat(q); eat(q) }) }",
            None,
        ),
        (
            "fun f() { val h = Res(0); eat(h); run({ return; run({ val q = Res(1); eat(q); eat(q) }) }) }",
            None,
        ),
        (
            "fun f() { val h = Res(0); eat(h); while (true) { break; run({ val q = Res(1); eat(q); eat(q) }) } }",
            None,
        ),
        (
            "fun f() { val h = Res(0); eat(h); run({ val q = Res(1); eat(q); eat(q) }) }",
            Some(("MOVE_UNAVAILABLE", 68)),
        ),
        // 分支的两臂都可达。
        (
            "fun f(c: Boolean) { val h = Res(0); eat(h); if (c) { look(Res(2)) } else { run({ val q = Res(1); eat(q); eat(q) }) } }",
            Some(("MOVE_UNAVAILABLE", 109)),
        ),
    ]);
}

#[test]
fn nothing_typed_calls_end_the_flow() {
    // 语句级的 Nothing 调用不返回，其后不可达，前端不检查（复审 L3a）；之前的错误照常判定。
    judged(&[
        ("fun f() { val h = Res(1); nope(); eat(h); eat(h) }", None),
        (
            "fun f() { val h = Res(0); eat(h); nope(); run({ val q = Res(1); eat(q); eat(q) }) }",
            None,
        ),
        (
            "fun f() { val h = Res(0); eat(h); run({ nope(); val q = Res(1); eat(q); eat(q) }) }",
            None,
        ),
        (
            "fun f() { val h = Res(1); eat(h); eat(h); nope() }",
            Some(("MOVE_UNAVAILABLE", 38)),
        ),
        (
            "fun f(c: Boolean) { val h = Res(1); if (c) { nope() }; eat(h); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 67)),
        ),
        // 表达式内的 Nothing 调用同样结束该路径（剩余分组 4）；另一臂交出的 `h` 已被移出（前端 L0131）。
        (
            "fun f() { val h = Res(1); look(if (true) h else nope()); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
    ]);
}

#[test]
fn loop_borrow_locals_inside_lambda_bodies_are_judged() {
    // Guide v0.94 R-loop（SPEC-1021）：外层循环中 lambda 体内的借用局部与循环体内的一样由通用规则
    // 判定，体的投影继承外层循环上下文后对照（v0.93 前端报 L0164，复审 L3b）。
    judged(&[
        (
            "fun f() { for (i in 0..3) { run({ val r = Res(1); borrow val b = r; look(b) }) } }",
            None,
        ),
        (
            "fun f() { for (i in 0..3) { run({ run({ val r = Res(1); borrow val b = r; look(b) }) }) } }",
            None,
        ),
        // L0135 "r" @72
        (
            "fun f() { for (i in 0..3) { run({ val r = Res(1); borrow val b = r; eat(r); look(b) }) } }",
            Some(("LOAN_CONFLICT", 72)),
        ),
    ]);
}

#[test]
fn lambdas_inside_an_index_stay_out_of_scope() {
    // 下标不逐项投影，其中的 lambda 体到不了体的投影（前端 L0131），报告范围外（复审 L3a）。
    let function = "fun f(xs: List<Res>) { look(xs[runi({ val q = Res(9); eat(q); eat(q); 0 })]) }";
    assert!(projected(function).is_err(), "{function}");
}

#[test]
fn exclusive_access_to_a_tracked_copyable_capture_is_checked_in_the_body() {
    // 捕获的外层 var 在闭包内只读。同名的体内 var 则仍可独占借用。
    judged(&[
        (
            "fun f() { var n = 1; run({ bumpi(&n) }) }",
            Some(("IMMUTABLE_CAPTURE", 33)),
        ),
        (
            "fun f() { var n = 1; run({ var n = 2; bumpi(&n) }); bumpi(&n) }",
            None,
        ),
    ]);
}

#[test]
fn a_lambda_with_an_unavailable_capture_is_not_checked() {
    // SPEC-0990：前端在形成处先查捕获可用；捕获已移出时报在体内的首次引用处，不再检查这个 lambda 的体
    // （体内 `eat(b)` 移出共享捕获的 L0133 不报）。其他 lambda 的体照常检查。
    judged(&[
        (
            "fun f(own b: Res) { val y = Res(1); eat(y); run({ eat(b); eat(y) }) }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
        // 体内多个错误（移出共享捕获 `b`、之后再读它）都不报，只报捕获 `y` 的首次引用（@63）。
        (
            "fun f(own b: Res) { val y = Res(1); eat(y); run({ eat(b); look(y); look(b) }) }",
            Some(("LOAN_UNAVAILABLE", 63)),
        ),
        // 循环中的 move lambda：形成处的移出在下一轮不可用，不是捕获检查失败；前端首轮照常检查体，
        // 报体内的 L0131（@90、@92），本规则不适用。
        (
            "fun f(c: Boolean) { val y = Res(1); while (c) { keepm(move { val z = Res(2); eat(z); look(z); look(y) }) } }",
            Some(("LOAN_UNAVAILABLE", 90)),
        ),
        (
            "fun f(c: Boolean) { val y = Res(1); while (c) { val g = move { val z = Res(2); eat(z); look(z); look(y) }; keepm(g) } }",
            Some(("LOAN_UNAVAILABLE", 92)),
        ),
        // SPEC-1012：循环中形成的 lambda，捕获的先前移出在 lambda 之前（循环前、同轮更早处或分支
        // 中）时首轮已不可用，前端同样不查体（体内 `eat(y)` 的 L0133 不报），报 `b` 的首次引用。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); eat(b); while (c) { run({ eat(y); look(b) }) } }",
            Some(("LOAN_UNAVAILABLE", 87)),
        ),
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); run({ eat(y); look(b) }) } }",
            Some(("LOAN_UNAVAILABLE", 87)),
        ),
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { if (c) { eat(b) } else { pi(1) }; run({ eat(y); look(b) }) } }",
            Some(("LOAN_UNAVAILABLE", 113)),
        ),
        // 对照：移出在 lambda 之后，只经回边不可用；前端首轮照常检查体，报 L0133（@70）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { run({ eat(y); look(b) }); eat(b) } }",
            Some(("MOVE_BORROWED", 70)),
        ),
        // 前端不查的体包括其中嵌套的 lambda（SPEC-1010 复查）：内层 `eat(v)` 的 L0133 不报。
        (
            "fun f() { val v = Res(1); val y = Res(2); val t = y; run({ run({ eat(v) }); look(y) }) }",
            Some(("LOAN_UNAVAILABLE", 81)),
        ),
        (
            "fun f() { val v = Res(1); val y = Res(2); val t = y; run({ look(y); run({ eat(v) }) }) }",
            Some(("LOAN_UNAVAILABLE", 64)),
        ),
        // 对照：失败的捕获属于后一个 lambda，前一个 lambda 的体照常报 L0133（@54）。
        (
            "fun f(own b: Res) { val y = Res(1); eat(y); run({ eat(b) }); run({ look(y) }) }",
            Some(("MOVE_BORROWED", 54)),
        ),
    ]);
}

#[test]
fn a_loop_whose_lambda_body_fails_skips_the_back_edge_check() {
    // SPEC-0996：循环体（含其中形成的 lambda 的体）有错误时，前端不再报回边造成的不可用。循环内
    // lambda 体移出共享捕获（L0133 @78）时，`eat(b)` 的下一轮再次移出不报。
    judged(&[
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); run({ eat(y) }) } }",
            Some(("MOVE_BORROWED", 78)),
        ),
        // 对照：lambda 体无错时照常报回边（L0131 @64，移出处）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); run({ look(y) }) } }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        // 出错的 lambda 在内层循环：内外两层循环体都有错误，外层的回边同样不报。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); while (c) { run({ eat(y) }) } } }",
            Some(("MOVE_BORROWED", 90)),
        ),
        // 出错的 lambda 在另一个循环：前一个循环的回边照常报（L0131 @64）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b) }; while (c) { run({ eat(y) }) } }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        // 体内无错的内层循环照常做回边检查，并报此前在外层移出的值（前端 L0131 @64、@87）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); run({ eat(y) }); while (c) { } } }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        (
            "fun f(own d: Res, c: Boolean) { val y = Res(1); while (c) { while (c) { look(d) }; eat(d); run({ eat(y) }); while (c) { } } }",
            Some(("LOAN_UNAVAILABLE", 87)),
        ),
        // 移出前的内层循环里的读取只经外层回边被拒绝，前端不报（只报 L0133 @101）。
        (
            "fun f(own d: Res, c: Boolean) { val y = Res(1); while (c) { while (c) { look(d) }; eat(d); run({ eat(y) }) } }",
            Some(("MOVE_BORROWED", 101)),
        ),
        // 出错的 lambda 在 break 分支、或循环有 continue：按词法所在循环判定（前端只报 L0133）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); if (c) { run({ eat(y) }); break } } }",
            Some(("MOVE_BORROWED", 87)),
        ),
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { eat(b); if (c) { continue }; run({ eat(y) }) } }",
            Some(("MOVE_BORROWED", 99)),
        ),
        // 移出在体内无错的内层循环中：内层照常报（L0131 @76）。
        (
            "fun f(own b: Res, c: Boolean) { val y = Res(1); while (c) { while (c) { eat(b) }; run({ eat(y) }) } }",
            Some(("MOVE_UNAVAILABLE", 76)),
        ),
    ]);
}

#[test]
fn a_lambda_with_a_conflicting_capture_is_not_checked() {
    // SPEC-1017：捕获在形成处与持有中的借用冲突（前端 L0135 在体内的首次引用）时，前端同样不再检查
    // 这个 lambda 的体：体内 `eat(q)` 的二次移出（L0131）不报，包括循环内形成与嵌套的 lambda。
    judged(&[
        (
            "fun f() { var h = Res(1); ib(&h, { val q = Res(2); eat(q); eat(q); look(h) }) }",
            Some(("LOAN_CONFLICT", 72)),
        ),
        (
            "fun f() { var h = Res(1); for (i in 0..2) { ib(&h, { val q = Res(2); eat(q); eat(q); look(h) }) } }",
            Some(("LOAN_CONFLICT", 90)),
        ),
        (
            "fun f() { var h = Res(1); ib(&h, { run({ val q = Res(2); eat(q); eat(q) }); look(h) }) }",
            Some(("LOAN_CONFLICT", 81)),
        ),
        // 捕获不冲突时体照常检查。
        (
            "fun f() { var h = Res(1); ib(&h, { val q = Res(2); eat(q); look(q) }) }",
            Some(("LOAN_UNAVAILABLE", 64)),
        ),
    ]);
}

#[test]
fn borrow_calls_inside_lambda_bodies_are_judged() {
    // SPEC-1035：lambda 体内的借用调用结果由体的投影按普通函数体规则逐项校验，不再被外层过时的
    // `reject_hidden_borrow_calls` 闸门提前挡在范围外。
    judged(&[
        // 捕获与无捕获 lambda 内的 `borrow val` 及借用调用实参。
        (
            "fun f(own a: Res) { run({ borrow val l0 = view(a); look(l0) }) }",
            None,
        ),
        (
            "fun f() { run({ val q = Res(1); borrow val l0 = view(q); look(l0) }) }",
            None,
        ),
        ("fun f(own a: Res) { run({ look(view(a)) }) }", None),
        // 共享捕获本身无移出权限（L0133），普通持有不改变这一点。
        // lambda 的 own 形参和体内局部拥有该值，活跃借用才使移出冲突（L0135）。
        (
            "fun f(own a: Res) { run({ borrow val l0 = view(a); eat(a); look(l0) }) }",
            Some(("MOVE_BORROWED", 55)),
        ),
        (
            "fun f(own a: Res) { run({ borrow val l0 = view(a); look(l0); eat(a) }) }",
            Some(("MOVE_BORROWED", 65)),
        ),
        (
            "fun f() { applyo { q -> borrow val l0 = view(q); eat(q); look(l0) } }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f() { run({ val q = Res(1); borrow val l0 = view(q); eat(q); look(l0) }) }",
            Some(("LOAN_CONFLICT", 61)),
        ),
        // 闭包局部与 move lambda。
        (
            "fun f(own a: Res) { val g = { borrow val l0 = view(a); look(l0) }; g(); eat(a) }",
            None,
        ),
        (
            "fun f(own a: Res) { val g = { borrow val l0 = view(a); look(l0) }; eat(a); g() }",
            Some(("LOAN_CONFLICT", 71)),
        ),
        (
            "fun f(own a: Res) { keepm(move { borrow val l0 = view(a); look(l0) }) }",
            None,
        ),
        // mutating 捕获上的借用局部与写入冲突（L0135）。
        (
            "fun f(own a: Res) { var x = a; run({ borrow val l0 = view(x); look(l0); x = Res(2) }) }",
            None,
        ),
        (
            "fun f(own a: Res) { var x = a; run({ borrow val l0 = view(x); x = Res(2); look(l0) }) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // 嵌套 lambda 与循环中的 lambda。
        (
            "fun f(own a: Res) { run({ run({ borrow val l0 = view(a); look(l0) }) }) }",
            None,
        ),
        (
            "fun f(own a: Res, c: Boolean) { while (c) { run({ borrow val l0 = view(a); look(l0) }) } }",
            None,
        ),
    ]);
    // 体内未经证明的借用调用（前端报 L0163）仍由体的投影拒绝为范围外，不静默放行。
    for function in [
        "fun f(own a: Res) { run({ val x = view(a); look(x) }) }",
        "fun f() { run({ val q = Res(1); val x = view(q); look(x) }) }",
    ] {
        assert_eq!(
            projected(function).err().as_deref(),
            Some("general: borrowed call result outside a proven return"),
            "{function}"
        );
    }
}
