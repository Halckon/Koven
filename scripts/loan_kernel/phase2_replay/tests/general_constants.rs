//! 通用投影：常量单元与短路执行（类型与事实接入）。含常量声明或读取的单元不发布基础视图，宿主改走
//! 独立的常量能力，前端以 `check_compilation_unit_constant_ownership` 判定同一单元；常量读取每次
//! 物化新值，投影中与字面量相同。`&&`/`||` 的右操作数按前端 `short_circuit_plan` 投影为必定、
//! 不求值或条件执行。期望值与同一单元上的前端逐例对照，注释为前端诊断；偏移从 `fun f` 起算，
//! None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun eatb(own r: Res): Boolean = true\n\
fun takes(own s: String): Unit {}\n\
fun views(s: String): Unit {}\n\
fun run(f: () -> Unit): Unit { f() }\n\
fun lookb(r: Res): Boolean = true\n";

const CONSTANTS: &str = "const val N = 3\n\
const val T = \"hi\"\n\
const val ON = true\n\
const val OFF = false\n";

fn projected(prelude: &str, function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{prelude}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

fn judged(prelude: &str, cases: &[(&str, Option<(&'static str, usize)>)]) {
    for (function, expected) in cases {
        assert_eq!(projected(prelude, function), Ok(*expected), "{function}");
    }
}

#[test]
fn constant_units_are_judged_through_the_constant_capability() {
    // 常量读取每次物化新值：String 常量两次按 own 传递不冲突，绑定到局部后照常移动。
    judged(
        CONSTANTS,
        &[
            (
                "fun f() { val r = Res(N); eat(r); eat(r) }",
                Some(("MOVE_UNAVAILABLE", 38)),
            ),
            ("fun f() { val r = Res(N); eat(r) }", None),
            (
                "fun f() { val s = T; takes(s); takes(s) }",
                Some(("MOVE_UNAVAILABLE", 37)),
            ),
            ("fun f() { val s = T; views(s); takes(s) }", None),
            (
                "fun f() { var s = T; s = T; takes(s); takes(s) }",
                Some(("MOVE_UNAVAILABLE", 44)),
            ),
            ("fun f() { val r = Res(N); run({ look(r) }); eat(r) }", None),
            // 前端不按常量折叠 `if` 条件（L0131）。
            (
                "fun f() { val r = Res(1); if (OFF) { eat(r) }; look(r) }",
                Some(("LOAN_UNAVAILABLE", 52)),
            ),
        ],
    );
}

#[test]
fn constant_short_circuits_follow_the_frontend_plan() {
    // 左操作数是 Boolean 常量或字面量时右操作数必定或不求值（前端 Always/Never）；其余条件执行。
    judged(
        CONSTANTS,
        &[
            (
                "fun f() { val r = Res(1); val b = OFF && eatb(r); look(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); val b = ON || eatb(r); look(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); val b = (OFF) && eatb(r); eat(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); val b = ON && eatb(r); look(r) }",
                Some(("LOAN_UNAVAILABLE", 54)),
            ),
            (
                "fun f() { val r = Res(1); val b = OFF || eatb(r); look(r) }",
                Some(("LOAN_UNAVAILABLE", 55)),
            ),
            (
                "fun f() { val r = Res(1); val b = !ON && eatb(r); look(r) }",
                Some(("LOAN_UNAVAILABLE", 55)),
            ),
            (
                "fun f() { val r = Res(1); val b = false && eatb(r); look(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); while (OFF && eatb(r)) { }; look(r) }",
                None,
            ),
        ],
    );
}

#[test]
fn ordinary_short_circuits_follow_the_frontend_plan() {
    // 基础单元按 typed 的普通 Boolean 结果事实（前端 `ordinary_condition_outcomes`）。
    judged(
        "",
        &[
            (
                "fun f() { val r = Res(1); val b = false && eatb(r); look(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); val b = true || eatb(r); look(r) }",
                None,
            ),
            (
                "fun f() { val r = Res(1); val b = !true && eatb(r); look(r) }",
                None,
            ),
            (
                "fun f(c: Boolean) { val r = Res(1); val b = (c && false) && eatb(r); look(r) }",
                None,
            ),
            (
                "fun f(c: Boolean) { val r = Res(1); val b = (c || true) || eatb(r); look(r) }",
                None,
            ),
            (
                "fun f(c: Boolean) { val r = Res(1); val b = (c || true) && eatb(r); look(r) }",
                Some(("LOAN_UNAVAILABLE", 73)),
            ),
            (
                "fun f(c: Boolean) { val r = Res(1); val b = c && eatb(r); look(r) }",
                Some(("LOAN_UNAVAILABLE", 63)),
            ),
        ],
    );
}

#[test]
fn skipped_operands_mentioning_open_locals_stay_out_of_scope() {
    // 不求值的右操作数中提到仍持有的闭包局部：前端按实际访问结束其持有（ASAP），宿主按语法提及
    // 关闭，报告范围外（复审）。
    for (prelude, function) in [
        (
            CONSTANTS,
            "fun f() { val r = Res(1); val h = { lookb(r) }; eat(r); val b = OFF && h() }",
        ),
        (
            "",
            "fun f() { val r = Res(1); val h = { lookb(r) }; eat(r); val b = false && h() }",
        ),
    ] {
        assert!(projected(prelude, function).is_err(), "{function}");
    }
    // 借用局部按词法提及持有，不求值的提及同样算（前端 L0135）。
    judged(
        "",
        &[(
            "fun f() { val r = Res(1); borrow val v = r; eat(r); val b = false && lookb(v) }",
            Some(("LOAN_CONFLICT", 48)),
        )],
    );
}
