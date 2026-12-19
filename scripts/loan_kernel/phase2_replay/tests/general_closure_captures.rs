//! 通用投影：闭包捕获 L1（闭包捕获提案 §3）。有捕获的普通 lambda 直接作 Borrow 实参时，每个捕获是
//! 本次调用的一个操作数：共享捕获为根上的 Shared 实参，mutating 捕获（体内直接赋值的本函数
//! Copyable 可变局部）为 Inout 实参，调用返回后不保留。move lambda 在形成处复制 Copyable 捕获、
//! 移出移动专属捕获，闭包值没有 loan。闭包捕获 L2：`val a = { .. }` 在形成处对每个捕获的根开启持有
//! （共享或独占），`a()` 与 Borrow 实参是使用，按 Guide 07 的 ASAP 在最后一次提到 `a` 的语句之后
//! 关闭，循环内使用时即离开循环之后。期望值与同一单元上的前端 `analyze_basic_unit_ownership`
//! 逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
class Box2(var a: Res, var n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun bump(inout r: Res): Unit {}\n\
fun pi(x: Int): Unit {}\n\
fun bumpi(inout x: Int): Unit {}\n\
fun run(f: () -> Unit): Unit { f() }\n\
fun runm(f: move () -> Unit): Unit { f() }\n\
fun keep(own f: () -> Unit): Unit {}\n\
fun keepm(own f: move () -> Unit): Unit {}\n\
fun apply(f: (Int) -> Unit, x: Int): Unit { f(x) }\n\
fun two(f: () -> Unit, g: () -> Unit): Unit { f(); g() }\n\
fun withr(f: () -> Unit, r: Res): Unit { f() }\n\
fun withe(f: () -> Unit, own r: Res): Unit { f() }\n\
fun withi(f: () -> Unit, inout r: Res): Unit { f() }\n\
fun onbb(f: (Box2) -> Unit): Unit {}\n\
fun onbo(f: (own Box2) -> Unit): Unit {}\n\
fun onbi(inout b: Box2, f: (inout Box2) -> Unit): Unit { f(&b) }\n";

const H: &str = "val h = Res(1);";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{}\n", function.replace("$H", H));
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
fn a_shared_capture_is_held_for_the_call() {
    judged(&[
        ("fun f() { $H run({ look(h) }); eat(h) }", None),
        ("fun f() { $H run { look(h) }; eat(h) }", None),
        ("fun f() { $H run({ look(h) }); run({ look(h) }) }", None),
        ("fun f() { $H withr({ look(h) }, h); eat(h) }", None),
        ("fun f() { $H withe({ look(h) }, Res(3)); eat(h) }", None),
        (
            "fun f() { $H for (i in 0..2) { run({ look(h) }) }; eat(h) }",
            None,
        ),
        ("fun f(inout r: Res) { run({ look(r) }) }", None),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ look(b.a) }) }",
            None,
        ),
        // L0135：同一调用中移出或独占捕获的根，主区间在后一个实参。
        (
            "fun f() { $H withe({ look(h) }, h) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        (
            "fun f() { var h = Res(1); withi({ look(h) }, &h) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        (
            "fun f(own r: Res) { withe({ look(r) }, r) }",
            Some(("LOAN_CONFLICT", 39)),
        ),
        // L0131：捕获已移出的值。
        (
            "fun f() { $H eat(h); run({ look(h) }) }",
            Some(("LOAN_UNAVAILABLE", 45)),
        ),
        (
            "fun f(c: Boolean) { $H if (c) { eat(h) }; run({ look(h) }) }",
            Some(("LOAN_UNAVAILABLE", 66)),
        ),
    ]);
}

#[test]
fn a_mutating_capture_is_exclusive_for_the_call() {
    judged(&[
        ("fun f() { var x = 0; run({ x = x + 1 }); pi(x) }", None),
        (
            "fun f() { var x = 0; run({ x = x + 1; x = x + 2 }); pi(x) }",
            None,
        ),
        (
            "fun f() { var x = 0; for (i in 0..2) { run({ x = x + i }) }; pi(x) }",
            None,
        ),
        ("fun f() { var x = 0; run({ pi(x) }); x = 2 }", None),
        // L0135 `x`：同一调用中再读或再写被独占捕获的局部。
        (
            "fun f() { var x = 0; apply({ v -> x = x + v }, x) }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        (
            "fun f() { var x = 0; two({ x = x + 1 }, { x = x + 2 }) }",
            Some(("LOAN_CONFLICT", 42)),
        ),
        (
            "fun f() { var x = 0; two({ x = x + 1 }, { pi(x) }) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
    ]);
}

#[test]
fn a_move_lambda_copies_or_moves_its_captures_when_formed() {
    judged(&[
        ("fun f(own r: Res) { keep(move { look(r) }) }", None),
        ("fun f(own r: Res): () -> Unit = move { look(r) }", None),
        ("fun f() { $H runm(move { look(h) }) }", None),
        (
            "fun f() { var n = 3; val a = move { pi(n) }; n = 4; a() }",
            None,
        ),
        // L0131：移入闭包之后再用源。
        (
            "fun f() { $H runm(move { look(h) }); look(h) }",
            Some(("LOAN_UNAVAILABLE", 55)),
        ),
        (
            "fun f() { $H keepm(move { look(h) }); eat(h) }",
            Some(("MOVE_UNAVAILABLE", 55)),
        ),
        (
            "fun f() { $H for (i in 0..2) { runm(move { look(h) }) } }",
            Some(("MOVE_UNAVAILABLE", 61)),
        ),
        // L0138：从 Borrow 形参移入闭包。
        (
            "fun f(r: Res) { val a = move { look(r) }; a() }",
            Some(("ILLEGAL_OWNED_CAPTURE", 36)),
        ),
    ]);
}

#[test]
fn a_move_capture_names_the_held_borrow_as_the_conflict() {
    let source = format!(
        "{PRE}fun f() {{ {H} borrow val held = h; keepm(move {{ look(h) }}); look(held) }}"
    );
    let projection = project(&source, "f").unwrap();
    let Err(Failure::Reject {
        code: "LOAN_CONFLICT",
        local: 0,
        span,
        conflict: Some(origin),
    }) = projection.check()
    else {
        panic!("the captured root must point to the live loan");
    };
    let capture = source.rfind("look(h)").unwrap() + "look(".len();
    let loan = source.rfind("borrow val held").unwrap();
    assert_eq!((span.start, span.end), (capture, capture + 1));
    assert_eq!((origin.start, origin.end), (loan, loan + "borrow".len()));
}

#[test]
fn unproven_captures_stay_out_of_scope() {
    // 捕获借用局部（L0164）与 move 闭包捕获借用局部
    // （L0138/L0164）报告范围外。
    for function in [
        "fun f() { $H borrow val t = h; run({ look(t) }) }",
        "fun f() { $H borrow val t = h; keep(move { look(t) }) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn direct_assignment_to_an_immutable_or_shared_capture_is_rejected() {
    // SPEC-1041：`val` 局部、`inout` 形参与外层共享捕获在 lambda 体内被直接赋值时保持共享捕获，
    // 仅捕获限制报 IMMUTABLE_CAPTURE（L0135），外层也不可写报 LOAN_IMMUTABLE（L0134）。
    judged(&[
        (
            "fun f(inout x: Int) { run({ x = x + 1 }) }",
            Some(("IMMUTABLE_CAPTURE", 28)),
        ),
        (
            "fun f() { var x = 0; run({ run({ x = 2 }) }) }",
            Some(("IMMUTABLE_CAPTURE", 33)),
        ),
        // 外层 lambda 已 mutating 捕获 Copyable/MoveOnly `var` 时，内层嵌套 lambda 仍不能越级获得写权限。
        (
            "fun f() { var x = 0; run({ x = 1; run({ x = 2 }) }) }",
            Some(("IMMUTABLE_CAPTURE", 40)),
        ),
        (
            "fun f() { var x = Res(1); run({ x = Res(2); run({ x = Res(3) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 50)),
        ),
        (
            "fun f() { run({ var x = 0; run({ x = 2 }); pi(x) }) }",
            None,
        ),
        (
            "fun f() { val x = 0; run({ x = 1 }) }",
            Some(("LOAN_IMMUTABLE", 27)),
        ),
        (
            "fun f() { var x = Res(1); run({ run({ x = Res(2) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 38)),
        ),
        (
            "fun f() { val x = Res(1); run({ x = Res(2) }) }",
            Some(("LOAN_IMMUTABLE", 32)),
        ),
        (
            "fun f() { var x = Res(1); val y = Res(2); run({ run({ x = y }) }) }",
            Some(("MOVE_BORROWED", 58)),
        ),
    ]);
}

#[test]
fn a_nested_lambda_is_projected_with_its_enclosing_body() {
    // SPEC-1010：嵌套 lambda 的捕获并入外层 lambda 的捕获，外层体投影时再按 lambda 规则处理内层：
    // 体内的捕获是借用绑定，内层移出它报 L0133，内层逃逸报 L0137。
    judged(&[
        ("fun f() { $H run({ run({ look(h) }) }); eat(h) }", None),
        ("fun f() { $H run({ run({ look(h) }) }); look(h) }", None),
        (
            "fun f() { $H run({ run({ eat(h) }) }) }",
            Some(("MOVE_BORROWED", 42)),
        ),
        (
            "fun f() { $H run({ keep({ look(h) }) }) }",
            Some(("CLOSURE_ESCAPE", 37)),
        ),
        (
            "fun f() { $H run({ run({ look(h) }); eat(h) }) }",
            Some(("MOVE_BORROWED", 54)),
        ),
        (
            "fun f() { $H eat(h); run({ run({ look(h) }) }) }",
            Some(("LOAN_UNAVAILABLE", 51)),
        ),
        // 外层体自己的局部被内层捕获。
        (
            "fun f() { $H run({ val u = Res(2); run({ eat(u) }); look(u) }) }",
            Some(("MOVE_BORROWED", 58)),
        ),
        (
            "fun f() { $H run({ val u = Res(2); run({ look(u) }); eat(u); look(h) }) }",
            None,
        ),
        // move lambda 外层；内层读外层的 mutating 目标；外层体内的闭包局部。
        ("fun f() { $H keep(move { run({ look(h) }) }) }", None),
        (
            "fun f() { $H runm(move { run({ eat(h) }) }) }",
            Some(("MOVE_BORROWED", 48)),
        ),
        (
            "fun f() { var x = 0; run({ run({ pi(x) }); x = 1 }) }",
            None,
        ),
        (
            "fun f() { $H run({ val a = { look(h) }; a() }); eat(h) }",
            None,
        ),
        // SPEC-1039：嵌套 lambda 内的赋值交由嵌套 lambda 自身判定（体内局部赋值接受，
        // 共享捕获的字段/元素写入由内核报 IMMUTABLE_CAPTURE / MOVE_BORROWED）。
        (
            "fun f() { $H run({ look(h); run({ var y = 1; y = 2 }) }) }",
            None,
        ),
        (
            "fun f() { var b = Box2(Res(1), 2); run({ run({ b.a = Res(3) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 47)),
        ),
        (
            "fun f(own a: Res) { var b = Box2(Res(1), 2); run({ run({ b.a = a }) }) }",
            Some(("MOVE_BORROWED", 63)),
        ),
        (
            "fun f() { var xs = mutableListOf(Res(1)); run({ run({ xs[0] = Res(2) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 54)),
        ),
    ]);
}

#[test]
fn a_field_write_through_a_shared_capture_is_rejected_in_the_body() {
    // SPEC-1011：以跟踪槽捕获为根的字段链赋值，捕获保持共享，体内的根是不可变的 Shared 根，写入
    // 由内核拒绝；前端 L0135 在赋值目标（借用形参的捕获为 L0134）。右值先出错时只报右值。
    judged(&[
        (
            "fun f() { var b = Box2(Res(1), 2); run({ b.n = 3 }) }",
            Some(("IMMUTABLE_CAPTURE", 41)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ b.a = Res(2) }) }",
            Some(("IMMUTABLE_CAPTURE", 41)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); val a = { b.n = 3 }; a() }",
            Some(("IMMUTABLE_CAPTURE", 45)),
        ),
        (
            "fun f(b: Box2) { run({ b.n = 3 }) }",
            Some(("LOAN_IMMUTABLE", 23)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); val r = Res(3); run({ b.a = r }) }",
            Some(("MOVE_BORROWED", 63)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ b.n = 3; eat(b.a) }) }",
            Some(("IMMUTABLE_CAPTURE", 41)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); eat(b.a); run({ b.n = 3 }) }",
            Some(("MOVE_COMPONENT", 41)),
        ),
        // lambda 外的字段写不受影响。
        (
            "fun f() { val b = Box2(Res(1), 2); run({ look(b.a) }); b.n = 4 }",
            None,
        ),
    ]);
    // move lambda 的捕获仍为范围外（下标目标见 SPEC-1014，体内自己局部的字段目标见 SPEC-1016）。
    let function = "fun f() { var b = Box2(Res(1), 2); keep(move { b.n = 3 }) }";
    assert!(projected(function).is_err(), "{function}");
}

#[test]
fn an_exclusive_borrow_of_a_shared_capture_is_rejected_in_the_body() {
    // SPEC-1013：体内以移动专属共享捕获为根（名称或字段链）的 `&` 实参，体内的根是不可变的 Shared
    // 根，独占借用由内核拒绝；前端 L0135 在 `&`（`val` 来源与借用形参为 L0134）。体内先移出时只报移出。
    judged(&[
        (
            "fun f() { var h = Res(1); run({ bump(&h) }) }",
            Some(("IMMUTABLE_CAPTURE", 37)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ bump(&b.a) }) }",
            Some(("IMMUTABLE_CAPTURE", 46)),
        ),
        (
            "fun f() { var h = Res(1); val g = Res(2); run({ withi({ look(g) }, &h) }) }",
            Some(("IMMUTABLE_CAPTURE", 67)),
        ),
        (
            "fun f() { val h = Res(1); run({ look(h); bump(&h) }); eat(h) }",
            Some(("LOAN_IMMUTABLE", 46)),
        ),
        (
            "fun f() { val h = Res(1); run({ eat(h); bump(&h) }) }",
            Some(("MOVE_BORROWED", 36)),
        ),
        (
            "fun f(r: Res) { run({ bump(&r) }) }",
            Some(("LOAN_IMMUTABLE", 27)),
        ),
    ]);
    // move lambda 的捕获仍为范围外。
    assert!(projected("fun f() { val h = Res(1); keep(move { bump(&h) }) }").is_err());
}

#[test]
fn captures_preserve_the_place_that_determines_writability() {
    // 可写根在共享捕获后才失去写权限。不可变根和 Borrow 形参则在进入闭包前就不能写。
    judged(&[
        (
            "fun f() { var x = 0; run({ bumpi(&x) }) }",
            Some(("IMMUTABLE_CAPTURE", 33)),
        ),
        (
            "fun f() { val x = 0; run({ bumpi(&x) }) }",
            Some(("LOAN_IMMUTABLE", 33)),
        ),
        (
            "fun f() { var x = 0; run({ run({ bumpi(&x) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 39)),
        ),
        (
            "fun f(b: Box2) { run({ run({ b.n = 3 }) }) }",
            Some(("LOAN_IMMUTABLE", 29)),
        ),
        (
            "fun f(inout x: Res) { keepm(move { look(x) }) }",
            Some(("ILLEGAL_OWNED_CAPTURE", 40)),
        ),
        (
            "fun f(own r: Res) { run({ keepm(move { look(r) }) }) }",
            Some(("ILLEGAL_OWNED_CAPTURE", 44)),
        ),
    ]);
}

#[test]
fn a_move_only_var_capture_is_replaced_in_the_body() {
    // SPEC-1020：lambda 体内直接赋值 `var` 的移动专属捕获，外层按独占捕获，体内与 Inout 形参相同：
    // 可整值替换，捕获期间外层的借用与之冲突，替换后的值在 lambda 之后可用。
    judged(&[
        ("fun f() { var x = Res(1); run({ x = Res(2) }) }", None),
        (
            "fun f() { var x = Res(1); run({ x = Res(2) }); look(x) }",
            None,
        ),
        (
            "fun f() { var x = Res(1); run({ look(x); x = Res(2) }) }",
            None,
        ),
        (
            "fun f() { var x = Res(1); run({ x = Res(2) }); eat(x) }",
            None,
        ),
        (
            "fun f(c: Boolean) { var x = Res(1); while (c) { run({ x = Res(2) }) }; look(x) }",
            None,
        ),
        (
            "fun f() { var x = Res(1); eat(x); run({ x = Res(2) }) }",
            Some(("LOAN_UNAVAILABLE", 40)),
        ),
        (
            "fun f() { var x = Res(1); withr({ x = Res(2) }, x) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        (
            "fun f() { var x = Res(1); withi({ x = Res(2) }, &x) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        (
            "fun f() { var x = Res(1); val y = Res(2); run({ x = y }); look(y) }",
            Some(("MOVE_BORROWED", 52)),
        ),
        // SPEC-1038：体内移出 mutating 捕获由内核按 `Root::Exclusive` 报 MOVE_BORROWED（前端 L0133）。
        (
            "fun f() { var x = Res(1); run({ eat(x); x = Res(2) }) }",
            Some(("MOVE_BORROWED", 36)),
        ),
        // SPEC-1040：体内对 mutating 捕获的独占借用与字段写由内核按不可变代理槽报 IMMUTABLE_CAPTURE（前端 L0135）。
        (
            "fun f() { var x = Res(1); run({ x = Res(2); bump(&x) }) }",
            Some(("IMMUTABLE_CAPTURE", 49)),
        ),
        (
            "fun f() { var b = Box2(Res(1), 2); run({ b = Box2(Res(2), 3); b.a = Res(4) }) }",
            Some(("IMMUTABLE_CAPTURE", 62)),
        ),
    ]);
}

#[test]
fn an_element_borrow_of_a_shared_capture_is_rejected_in_the_body() {
    // SPEC-1019：直接下标的 `&` 实参以移动专属共享捕获为根时，与名称、字段链（SPEC-1013）相同，
    // 体内的根是不可变的 Shared 根，独占借用由内核拒绝；前端 L0135 在 `&`（借用形参为 L0134）。
    // 前端在 `&` 处报告，下标表达式的求值次序不影响首条诊断，下标提到体内局部同样判定。
    judged(&[
        (
            "fun f() { var xs = mutableListOf(Res(1)); run({ bump(&xs[0]) }) }",
            Some(("IMMUTABLE_CAPTURE", 53)),
        ),
        (
            "fun f() { val xs = mutableListOf(Res(1)); run({ look(xs[0]); bump(&xs[0]) }); look(xs[0]) }",
            Some(("IMMUTABLE_CAPTURE", 66)),
        ),
        (
            "fun f(i: Int) { var xs = mutableListOf(Res(1)); run({ bump(&xs[i]) }) }",
            Some(("IMMUTABLE_CAPTURE", 59)),
        ),
        (
            "fun f() { val xs = mutableListOf(Res(1)); run({ val k = 0; bump(&xs[k]) }) }",
            Some(("IMMUTABLE_CAPTURE", 64)),
        ),
        (
            "fun f() { var ns = mutableListOf(1); run({ bumpi(&ns[0]) }) }",
            Some(("IMMUTABLE_CAPTURE", 49)),
        ),
        (
            "fun f() { var xs = mutableListOf(Res(1)); run({ run({ bump(&xs[0]) }) }) }",
            Some(("IMMUTABLE_CAPTURE", 59)),
        ),
        (
            "fun f(xs: MutableList<Res>) { run({ bump(&xs[0]) }) }",
            Some(("LOAN_IMMUTABLE", 41)),
        ),
        (
            "fun f() { val xs = mutableListOf(Res(1)); run({ val ys = xs; bump(&xs[0]) }) }",
            Some(("MOVE_BORROWED", 57)),
        ),
        // 体内局部为根的下标照普通函数判定。
        (
            "fun f() { run({ var ys = mutableListOf(Res(2)); bump(&ys[0]); look(ys[0]) }) }",
            None,
        ),
    ]);
}

#[test]
fn an_element_write_through_a_shared_capture_is_rejected_in_the_body() {
    // SPEC-1014：直接下标赋值，下标与右值都不提到局部或形参时，捕获保持共享，体内由内核按 Shared
    // 根拒绝；前端 L0135 在整个下标目标（借用形参为 L0134）。
    judged(&[
        (
            "fun f() { var xs = mutableListOf(Res(1)); run({ xs[0] = Res(2) }) }",
            Some(("IMMUTABLE_CAPTURE", 48)),
        ),
        (
            "fun f() { val xs = mutableListOf(Res(1)); run({ look(xs[0]); xs[0] = Res(2) }); look(xs[0]) }",
            Some(("IMMUTABLE_CAPTURE", 61)),
        ),
        (
            "fun f(xs: MutableList<Res>) { run({ xs[0] = Res(2) }) }",
            Some(("LOAN_IMMUTABLE", 36)),
        ),
        (
            "fun f() { val ns = mutableListOf(1); run({ ns[0] = 2 }) }",
            Some(("IMMUTABLE_CAPTURE", 43)),
        ),
        (
            "fun f() { val xs = mutableListOf(Res(1)); val a = { xs[0] = Res(2) }; a() }",
            Some(("IMMUTABLE_CAPTURE", 52)),
        ),
    ]);
    // 捕获元素赋值保留 SPEC-1014 的边界。右值或下标提到局部时仍为范围外。
    for function in [
        "fun f() { val xs = mutableListOf(Res(1)); val v = Res(3); run({ xs[0] = v }) }",
        "fun f() { val xs = mutableListOf(Res(1)); val i = 0; run({ xs[i] = Res(2) }) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn a_closure_local_holds_its_captures_until_its_last_use() {
    judged(&[
        ("fun f() { $H val a = { look(h) }; a(); eat(h) }", None),
        ("fun f() { $H val a = { look(h) }; eat(h) }", None),
        ("fun f() { $H val a = { look(h) }; look(h); a() }", None),
        ("fun f() { $H val a = { look(h) }; run(a); eat(h) }", None),
        // Borrow 形参的共享捕获不开启持有，其余捕获照常。
        ("fun f(r: Res) { val a = { look(r) }; a() }", None),
        (
            "fun f(r: Res) { val g = Res(2); val a = { look(r); look(g) }; a(); eat(g) }",
            None,
        ),
        (
            "fun f() { $H if (true) { val a = { look(h) }; a() }; eat(h) }",
            None,
        ),
        // 声明之前的提前返回与闭包无关。
        (
            "fun f(c: Boolean) { $H if (c) { look(h); return }; val a = { look(h) }; a(); eat(h) }",
            None,
        ),
        // `return` 按借用局部在出口关闭。
        (
            "fun f(c: Boolean) { $H val a = { look(h) }; if (c) { return }; a(); eat(h) }",
            None,
        ),
        // L0135：持有期间移出或独占借用共享捕获的根，主区间在外部访问。
        (
            "fun f() { $H val a = { look(h) }; eat(h); a() }",
            Some(("LOAN_CONFLICT", 51)),
        ),
        (
            "fun f(c: Boolean) { $H val a = { look(h) }; if (c) { eat(h) }; a() }",
            Some(("LOAN_CONFLICT", 70)),
        ),
        (
            "fun f(inout r: Res) { val a = { look(r) }; bump(&r); a() }",
            Some(("LOAN_CONFLICT", 48)),
        ),
    ]);
}

#[test]
fn a_mutating_closure_local_is_exclusive_until_its_last_use() {
    judged(&[
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; a(); x = 5 }",
            None,
        ),
        // 提前返回之前的访问在每条路径上都先于 `a` 的使用：L0135。
        (
            "fun f(c: Boolean) { var x = 0; val a = { x = x + 1 }; pi(x); if (c) { return }; a() }",
            Some(("LOAN_CONFLICT", 57)),
        ),
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; a(); a(); pi(x) }",
            None,
        ),
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; run(a); pi(x) }",
            None,
        ),
        // 循环内使用：离开循环的边结束（Guide 10 ASAP）。
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; for (i in 0..2) { a() }; pi(x) }",
            None,
        ),
        // L0135：持有期间读、写或另一闭包形成；move 闭包形成时复制捕获也是读取。
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; x = 5; a() }",
            Some(("LOAN_CONFLICT", 44)),
        ),
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; pi(x); a() }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; val b = { pi(x) }; a(); b() }",
            Some(("LOAN_CONFLICT", 57)),
        ),
        (
            "fun f() { var x = 0; val a = { x = x + 1 }; val b = move { pi(x) }; a(); b() }",
            Some(("LOAN_CONFLICT", 62)),
        ),
    ]);
}

#[test]
fn unproven_closure_locals_stay_out_of_scope() {
    for function in [
        // 复制闭包值、逃逸（L0137）、`var` 闭包。
        "fun f() { $H val a = { look(h) }; val b = a; b(); eat(h) }",
        "fun f() { $H var a = { look(h) }; a() }",
        // 派生借用只能跟住第一个捕获的持有：前端 L0135，接受即静默丢失。
        "fun f() { $H val g = Res(2); val a = { look(h); look(g) }; borrow val b = a; eat(g); b() }",
        // 共享闭包在循环内使用：前端持有到作用域结束，比 Guide 严（提案 §2）。
        "fun f() { $H val a = { look(h) }; for (i in 0..2) { a() }; eat(h) }",
        // 前端按路径、按表达式放置 ASAP 关闭点，比按语句放置的关闭更早：最后一次使用所在的语句又
        // 访问捕获的根（分支、同一调用、循环的出口路径），或提前返回的路径上访问。前三例前端接受，
        // `while` 条件一例前端 L0135，同样归入范围外。
        "fun f(c: Boolean) { var x = 0; val a = { x = x + 1 }; if (c) { a() } else { pi(x) }; pi(x) }",
        "fun f() { $H val a = { look(h) }; withr(a, h) }",
        "fun f(c: Boolean) { var x = 0; val a = { x = x + 1 }; while (c) { a(); pi(x); break } }",
        "fun f() { var x = 0; val a = { x = x + 1 }; while (x < 3) { a() } }",
        "fun f(c: Boolean) { $H val a = { look(h) }; if (c) { eat(h); return }; a() }",
        // 被另一闭包捕获（嵌套闭包持有到作用域结束，Guide 10）、循环内声明。
        "fun f() { $H val a = { look(h) }; run({ a() }); eat(h) }",
        "fun f() { var x = 0; for (i in 0..2) { val a = { x = x + 1 }; a() }; pi(x) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn escaping_closures_are_rejected() {
    // L0137：立即 lambda 与闭包局部交给 Value 形参（逃逸检查见 general_closure_escape）。
    for (function, expected) in [
        ("fun f() { $H keep({ look(h) }) }", ("CLOSURE_ESCAPE", 31)),
        (
            "fun f() { $H val a = { look(h) }; keep(a) }",
            ("CLOSURE_ESCAPE", 52),
        ),
    ] {
        assert_eq!(projected(function), Ok(Some(expected)), "{function}");
    }
}

#[test]
fn a_write_rooted_in_the_body_is_judged_by_the_body() {
    // SPEC-1016：根在 lambda 内声明（体内局部、lambda 形参）的字段写、元素写、`&` 实参由体的投影照
    // 普通函数判定；lambda 外的符号仍按捕获规则处理。
    judged(&[
        (
            "fun f() { run({ val c = Box2(Res(2), 3); c.n = 4 }) }",
            None,
        ),
        (
            "fun f() { run({ val c = Box2(Res(2), 3); c.a = Res(5); look(c.a) }) }",
            None,
        ),
        (
            "fun f() { run({ val c = Box2(Res(2), 3); bump(&c.a) }) }",
            None,
        ),
        (
            "fun f() { var b = Box2(Res(1), 2); onbi(&b, { t -> t.n = t.n + 2 }) }",
            None,
        ),
        (
            "fun f() { var b = Box2(Res(1), 2); onbi(&b, { t -> bump(&t.a) }) }",
            None,
        ),
        (
            "fun f() { var b = Box2(Res(1), 2); onbi(&b, { t -> t.a = Res(9) }) }",
            None,
        ),
        ("fun f() { onbo({ t -> t.n = 3 }) }", None),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ val c = Box2(Res(2), 3); c.n = b.n }) }",
            None,
        ),
        (
            "fun f() { run({ val c = Box2(Res(2), 3); borrow val y = c.a; c.n = 4; look(y) }) }",
            None,
        ),
        // L0134：Borrow 形参；L0131：已移出；L0135：持有中的借用、共享捕获的字段写；L0133：移出共享捕获。
        (
            "fun f() { onbb({ t -> t.n = 3 }) }",
            Some(("LOAN_IMMUTABLE", 22)),
        ),
        (
            "fun f() { run({ val c = Box2(Res(2), 3); val d = c; c.n = 4 }) }",
            Some(("LOAN_UNAVAILABLE", 52)),
        ),
        (
            "fun f() { run({ val c = Box2(Res(2), 3); borrow val y = c; c.n = 4; look(y.a) }) }",
            Some(("LOAN_CONFLICT", 59)),
        ),
        (
            "fun f() { val b = Box2(Res(1), 2); run({ val c = Box2(Res(2), 3); c.n = 4; b.n = 5 }) }",
            Some(("IMMUTABLE_CAPTURE", 75)),
        ),
        (
            "fun f() { val r = Res(1); run({ val c = Box2(Res(2), 3); c.a = r }) }",
            Some(("MOVE_BORROWED", 63)),
        ),
    ]);
    // 根在外层 lambda 声明、写在嵌套 lambda 中：嵌套 lambda 的体随外层体投影，外层输入分不出内层的
    // 捕获失败（前端 L0135 在内层的 `c`、不查内层的体），仍为范围外。
    for function in [
        "fun f() { run({ var c = Box2(Res(2), 3); onbi(&c, { t -> bump(&c.a) }) }) }",
        "fun f() { run({ val c = Box2(Res(2), 3); run({ bump(&c.a) }) }) }",
    ] {
        let error = projected(function).expect_err(function);
        assert!(
            error.contains("lambda writes outside its body"),
            "{function}: {error}"
        );
    }
    // lambda 自身的局部没有捕获限制，可替换元素，但仍不能变异 val 容器根。
    judged(&[
        (
            "fun f() { run({ val xs = mutableListOf(Res(1)); xs[0] = Res(2) }) }",
            None,
        ),
        (
            "fun f() { run({ val xs = mutableListOf(Res(1)); xs[0] = Res(2); xs.add(Res(3)) }) }",
            Some(("LOAN_IMMUTABLE", 64)),
        ),
    ]);
}
