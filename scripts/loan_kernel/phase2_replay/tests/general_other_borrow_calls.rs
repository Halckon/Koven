//! 通用投影：其他借用调用（调用结果提案 §3 B）。Map `requireValue(key): borrow V from this` 作借用
//! 局部初值，来源是 receiver；借用调用的 Copyable 结果交给其可空类型的形参时在实参处复制（前端
//! `borrow_call_argument` 的 `copies`），借用随即结束，外层调用不保留来源。期望值与同一单元上的
//! 前端 `analyze_basic_unit_ownership` 逐例对照，注释为前端诊断；偏移从 `fun f` 起算，None 为
//! 双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project_with_standard;
use lang_frontend_kernel::Failure;

const PRE: &str = "class Boxed(val value: Int)\n\
class R(val id: Int)\n\
class Hr(var r: R, var n: Int)\n\
fun view(source: Boxed, aux: Boxed): borrow Int from source = source.value\n\
fun viewr(source: Hr): borrow R from source = source.r\n\
fun observe(value: Int?): Unit {}\n\
fun observer(value: R?): Unit {}\n\
fun eatb(own b: Boxed): Unit {}\n\
fun two(value: Int?, own b: Boxed): Unit {}\n\
fun twoi(value: Int, own b: Boxed): Unit {}\n\
fun twon(value: Int?, inout b: Boxed): Unit {}\n\
fun eatr(own r: R): Unit {}\n\
fun lookr(r: R): Unit {}\n\
fun viewrr(source: R): borrow R from source = source\n";

const B: &str = "val boxed = Boxed(7); val aux = Boxed(9);";
const M: &str = "var map = mutableMapOf<Int, R>(); map.put(1, R(1));";

fn projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{PRE}{}\n", function.replace("$B", B).replace("$M", M));
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project_with_standard(&source, "case.ko", "f")?;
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
fn a_required_map_value_holds_the_map() {
    judged(&[
        (
            "fun f() { $M borrow val item = map.requireValue(1); lookr(item) }",
            None,
        ),
        (
            "fun f() { val map = mapOf<Int, R>(); borrow val item = map.requireValue(1); lookr(item) }",
            None,
        ),
        (
            "fun f() { var map = mutableMapOf<Int, IntRange>(); map.put(1, 1..3); borrow val item = map.requireValue(1); val copy = item; map.put(2, 1..2) }",
            None,
        ),
        // L0135 `map`：借用存活期间改写 Map。
        (
            "fun f() { $M borrow val item = map.requireValue(1); map.put(2, R(2)); lookr(item) }",
            Some(("LOAN_CONFLICT", 101)),
        ),
        (
            "fun f() { var map = mutableMapOf<Int, IntRange>(); map.put(1, 1..3); borrow val item = map.requireValue(1); map.put(2, 1..2); val copy = item }",
            Some(("LOAN_CONFLICT", 108)),
        ),
        // L0133 `item`：移出借用局部（SPEC-1037）。
        (
            "fun f() { $M borrow val item = map.requireValue(1); eatr(item) }",
            Some(("MOVE_BORROWED", 106)),
        ),
    ]);
}

#[test]
fn a_copyable_result_converted_to_nullable_is_copied_at_the_argument() {
    judged(&[
        ("fun f() { $B observe(view(boxed, aux)) }", None),
        (
            "fun f() { $B observe(view(boxed, aux)); eatb(boxed) }",
            None,
        ),
        // 复制之后借用已结束：同一调用中再移出或独占来源前端接受。
        ("fun f() { $B two(view(boxed, aux), boxed) }", None),
        (
            "fun f() { var boxed = Boxed(7); val aux = Boxed(9); twon(view(boxed, aux), &boxed) }",
            None,
        ),
        // 对照：不转换时借用持续到调用结束，L0135 `boxed`。
        (
            "fun f() { $B twoi(view(boxed, aux), boxed) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        // L0131 `boxed`：来源已移出。
        (
            "fun f() { $B eatb(boxed); observe(view(boxed, aux)) }",
            Some(("LOAN_UNAVAILABLE", 78)),
        ),
    ]);
}

#[test]
fn other_continuations_stay_out_of_scope() {
    // 移动专属结果的可空转换、立即使用的 `requireValue`、Own 实参与可空局部前端报 L0163/L0164。
    // 宿主不复制这些准入规则。
    for function in [
        "fun f() { val h = Hr(R(1), 2); observer(viewr(h)) }",
        "fun f() { $M lookr(map.requireValue(1)); map.put(2, R(2)) }",
        "fun f() { $B val k: Int? = view(boxed, aux); eatb(boxed) }",
        // 来源经借用局部回到 Inout 形参：前端把借用局部换成其来源后报 L0164（不放行独占根上的
        // 借用调用来源）。
        "fun f(inout boxed: Boxed) { val aux = Boxed(9); borrow val bb = boxed; observe(view(bb, aux)) }",
        "fun f(inout boxed: Boxed) { val aux = Boxed(9); borrow val bb = boxed; borrow val b2 = bb; observe(view(b2, aux)) }",
        "fun f(inout boxed: Boxed) { val aux = Boxed(9); borrow val bb = boxed; two(view(bb, aux), aux) }",
        "fun f(inout map: MutableMap<Int, R>) { borrow val item = map.requireValue(1); lookr(viewrr(item)) }",
        "fun f(inout map: MutableMap<Int, R>) { borrow val mm = map; borrow val item = mm.requireValue(1); lookr(viewrr(item)) }",
    ] {
        assert!(projected(function).is_err(), "{function}");
    }
}

#[test]
fn with_value_borrows_the_map_while_its_action_runs() {
    // Guide 12：`withValue(key, action)` 借用 receiver 与 key，存在时同步调用 action；action 作为立即
    // 执行的 lambda，其捕获成为本次调用的操作数。期望值为前端诊断，偏移从 `fun f` 起算。
    judged(&[
        (
            "fun f() { $M val ok = map.withValue(1, { item -> lookr(item) }) }",
            None,
        ),
        // 捕获的 binding 在 v1 闭包中不可变：L0135 @98 "map"。
        (
            "fun f() { $M val ok = map.withValue(1, { item -> map.put(2, R(2)) }) }",
            Some(("IMMUTABLE_CAPTURE", 98)),
        ),
        // L0131 @121：捕获已移出的 `r`。
        (
            "fun f(own r: R) { $M eatr(r); val ok = map.withValue(1, { item -> lookr(r) }) }",
            Some(("LOAN_UNAVAILABLE", 121)),
        ),
        // L0131 @108：`consume()` 之后的 receiver。
        (
            "fun f() { $M val m2: Map<Int, R> = map.consume(); val ok = map.withValue(1, { item -> lookr(item) }) }",
            Some(("LOAN_UNAVAILABLE", 108)),
        ),
        // L0133 @103：条目借用不可移出。
        (
            "fun f() { $M val ok = map.withValue(1, { item -> eatr(item) }) }",
            Some(("MOVE_BORROWED", 103)),
        ),
        // L0133 @111：共享捕获不可移出。
        (
            "fun f(own r: R) { $M val ok = map.withValue(1, { item -> eatr(r) }) }",
            Some(("MOVE_BORROWED", 111)),
        ),
        // 前端接受给捕获的 `var` 重新赋值：移动专属的 mutating 捕获在体内按独占槽替换（SPEC-1020）。
        (
            "fun f() { $M var other = R(3); val ok = map.withValue(1, { item -> other = R(4) }) }",
            None,
        ),
    ]);
}

const RECEIVER_PRE: &str = "class R(val id: Int)\n\
class Holder<T>(val item: T) {\n\
    fun get(): borrow T from this = this.item\n\
    fun getWith(inout n: Int): borrow T from this = this.item\n\
}\n\
class PairH(val left: Holder<String>, var right: R)\n\
fun eatH(own h: Holder<String>): Unit {}\n\
fun lookS(s: String): Unit {}\n\
fun viewS(h: Holder<String>): borrow String from h = h.item\n\
fun viewSWith(h: Holder<String>, inout n: Int): borrow String from h = h.item\n\
fun both(s: String, own h: Holder<String>): Unit {}\n\
fun bothI(i: Int, own h: Holder<Int>): Unit {}\n\
fun bothIN(i: Int?, own h: Holder<Int>): Unit {}\n\
fun bothP(s: String, inout r: R): Unit {}\n";

fn receiver_projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{RECEIVER_PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project_with_standard(&source, "receiver_case.ko", "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn receiver_borrow_return_and_println_match_frontend() {
    for (function, expected) in [
        ("fun f() { val h = Holder(\"x\"); println(h.get()) }", None),
        ("fun f() { val h = Holder(\"x\"); lookS(h.get()) }", None),
        ("fun f(h: Holder<String>) { println(viewS(h)) }", None),
        (
            "fun f() { val h = Holder(\"x\"); borrow val s = h.get(); println(s) }",
            None,
        ),
        (
            "fun f() { val h = Holder(\"x\"); borrow val s = h.get(); println(s); eatH(h) }",
            None,
        ),
        (
            "fun f() { var n = 0; val h = Holder(\"x\"); borrow val s = h.getWith(&n); println(s) }",
            None,
        ),
        (
            "fun f(inout h: Holder<String>) { borrow val s = h.get(); println(s) }",
            None,
        ),
        (
            "fun f() { val h = Holder(\"x\"); borrow val b = h; borrow val s = b.get(); println(s) }",
            None,
        ),
        (
            "fun f() { val p = PairH(Holder(\"x\"), R(1)); bothP(p.left.get(), &p.right) }",
            None,
        ),
        (
            "fun f() { val p = PairH(Holder(\"x\"), R(1)); borrow val s = p.left.get(); bothP(s, &p.right) }",
            None,
        ),
        (
            "fun f(h: Holder<String>): borrow String from h = h.get()",
            None,
        ),
        ("fun f() { val h = Holder(1); bothIN(h.get(), h) }", None),
        // L0135 `h`：同一调用里借用 receiver 的返回结果并移出 receiver。
        (
            "fun f() { val h = Holder(\"x\"); both(h.get(), h) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        // L0131 `h`：移出后再经 receiver 借用返回传给 `println`。
        (
            "fun f() { val h = Holder(\"x\"); eatH(h); println(h.get()) }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        // L0131 `h`：移出后再经参数借用返回传给 `println`。
        (
            "fun f(own h: Holder<String>) { eatH(h); println(viewS(h)) }",
            Some(("LOAN_UNAVAILABLE", 54)),
        ),
        // L0135 `h`：借用局部存活期间移出 receiver。
        (
            "fun f() { val h = Holder(\"x\"); borrow val s = h.get(); eatH(h); println(s) }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        // L0135 `h`：经派生借用局部调用 `get()` 期间移出根对象。
        (
            "fun f() { val h = Holder(\"x\"); borrow val b = h; borrow val s = b.get(); eatH(h); println(s) }",
            Some(("LOAN_CONFLICT", 78)),
        ),
        // L0135 `h`：不发生可空复制时 Copyable 借用结果仍持有 receiver。
        (
            "fun f() { val h = Holder(1); bothI(h.get(), h) }",
            Some(("LOAN_CONFLICT", 44)),
        ),
    ] {
        assert_eq!(receiver_projected(function), Ok(expected), "{function}");
    }
}

#[test]
fn receiver_borrow_return_unsupported_forms_stay_out_of_scope() {
    for function in [
        "fun f() { var n = 0; val h = Holder(\"x\"); lookS(h.getWith(&n)) }",
        "fun f(inout h: Holder<String>) { println(h.get()) }",
        "fun f() { println(Holder(\"x\").get()) }",
        "fun f(c: Boolean) { val h = Holder(\"x\"); if (c) { println(h.get()) } }",
        "fun f() { val h = Holder(\"x\"); val s = h.get(); println(s) }",
        "fun f() { val hh = Holder(Holder(\"x\")); println(hh.get().get()) }",
        "fun f(h: Holder<String>) { var n = 0; println(viewSWith(h, &n)) }",
        "fun f(inout h: Holder<String>) { println(viewS(h)) }",
        "fun f(h: Holder<String>, own h2: Holder<String>): borrow String from h = h2.get()",
    ] {
        assert!(receiver_projected(function).is_err(), "{function}");
    }
}

const LAMBDA_BORROW_PRE: &str = "class Res(val id: Int)\n\
class Holder(val a: Res, var n: Int)\n\
fun run(action: () -> Unit): Unit { action() }\n\
fun view(r: Res): borrow Res from r = r\n\
fun viewh(h: Holder): borrow Res from h = h.a\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n";

fn lambda_borrow_projected(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let source = format!("{LAMBDA_BORROW_PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project_with_standard(&source, "lambda_borrow_case.ko", "f")?;
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn borrow_calls_inside_projected_lambdas_match_frontend() {
    for (function, expected) in [
        (
            "fun f() { run({ val x = Res(10); borrow val l0 = view(x) }) }",
            None,
        ),
        (
            "fun f() { run({ val x = Res(10); borrow val l0 = view(x); look(l0) }) }",
            None,
        ),
        (
            "fun f() { run({ val x = Res(10); borrow val l0 = view(x); look(l0); eat(x) }) }",
            None,
        ),
        (
            "fun f() { var x = Res(10); run({ borrow val l0 = view(x) }) }",
            None,
        ),
        (
            "fun f() { var x = Res(10); run({ borrow val l0 = view(x); look(l0) }) }",
            None,
        ),
        ("fun f() { var x = Res(10); run({ look(view(x)) }) }", None),
        (
            "fun f() { var x = Res(10); var h = Holder(Res(12), 0); borrow val l0 = viewh(h); x = Res(9); run({ borrow val l0 = view(x) }) }",
            None,
        ),
        (
            "fun f() { var x = Res(10); val c = move { borrow val l0 = view(x) }; c() }",
            None,
        ),
        // lambda 内借用局部存活期间移出自身局部：L0135 `x`。
        (
            "fun f() { run({ val x = Res(10); borrow val l0 = view(x); eat(x); look(l0) }) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // 共享捕获不能在 lambda 内移出：L0133 `x`。
        (
            "fun f() { val x = Res(10); run({ borrow val l0 = view(x); eat(x) }) }",
            Some(("MOVE_BORROWED", 62)),
        ),
        // 闭包局部持有期间移出捕获根：L0135 `x`。
        (
            "fun f() { var x = Res(10); val c = { borrow val l0 = view(x) }; eat(x); c() }",
            Some(("LOAN_CONFLICT", 68)),
        ),
    ] {
        assert_eq!(
            lambda_borrow_projected(function),
            Ok(expected),
            "{function}"
        );
    }
    for function in [
        "fun f() { var x = Res(10); run({ val s = view(x) }) }",
        "fun f() { run({ val s = view(Res(10)) }) }",
    ] {
        assert!(lambda_borrow_projected(function).is_err(), "{function}");
    }
}
