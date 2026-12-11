//! 通用投影的回归：固定差分源码的判定和首个拒绝位置与前端一致，范围外构造显式报告。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const STRAIGHT: &str = include_str!("../../differential_cases/move-to-local.ko");
const STRAIGHT_ERR: &str = include_str!("../../differential_cases/use-after-move.ko");
const BRANCH: &str = include_str!("../../differential_cases/move-other-owner-before-join.ko");
const BRANCH_ERR: &str = include_str!("../../differential_cases/use-after-conditional-move.ko");
const LOOP: &str = include_str!("../../differential_cases/fresh-owner-on-loop-backedge.ko");
const LOOP_ERR: &str = include_str!("../../differential_cases/use-after-loop-backedge.ko");
const CALL: &str = include_str!("../../differential_cases/move-after-shared-call.ko");

/// 返回首个拒绝的主区间文本；通过时返回 None。
fn verdict(source: &str, function: &str) -> Option<String> {
    let projection = project(source, function).expect("投影应在范围内");
    assert!(projection.tracked > 0, "固定样例都含有移动专属槽");
    match check_flow(projection.input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => {
            Some(format!("{code} {}", &source[span.start..span.end]))
        }
        Err(other) => panic!("内核未给出判定：{other:?}"),
    }
}

#[test]
fn the_six_whole_value_pairs_reject_exactly_where_the_frontend_reports_the_later_use() {
    // 前端对三份拒例的 L0131 均指向最后的 `return original` 名称；正例全部通过。
    for source in [STRAIGHT, BRANCH, LOOP] {
        assert_eq!(verdict(source, "transfer"), None);
    }
    for source in [STRAIGHT_ERR, BRANCH_ERR] {
        assert_eq!(
            verdict(source, "transfer").as_deref(),
            Some("MOVE_UNAVAILABLE original")
        );
    }
    // 回边样例在第二轮循环体内再次移出 original。
    assert_eq!(
        verdict(LOOP_ERR, "transfer").as_deref(),
        Some("MOVE_UNAVAILABLE original")
    );
}

#[test]
fn call_arguments_take_the_modes_selected_by_phase_2() {
    // inspect(borrow, own)：借用 original、交付 unrelated，之后仍可返回 original。
    assert_eq!(verdict(CALL, "transfer"), None);
    let consumed = CALL.replace(
        "inspect(original, unrelated)",
        "inspect(unrelated, original)",
    );
    assert_eq!(
        verdict(&consumed, "transfer").as_deref(),
        Some("MOVE_UNAVAILABLE original")
    );
}

#[test]
fn early_returns_close_nested_storage_and_loops_reach_their_exits() {
    let source = "class Resource(val id: Int)\n\
fun sink(own value: Resource) {}\n\
fun run(flag: Boolean) {\n    val root = Resource(0)\n    while (flag) {\n        val inner = Resource(1)\n        if (flag) {\n            sink(inner)\n            return\n        }\n        sink(inner)\n        if (flag) { break }\n    }\n    sink(root)\n}\n";
    assert_eq!(verdict(source, "run"), None);
    let twice = source.replace(
        "        sink(inner)\n        if",
        "        sink(root)\n        if",
    );
    assert_eq!(
        verdict(&twice, "run").as_deref(),
        Some("MOVE_UNAVAILABLE root")
    );
}

#[test]
fn constructs_that_touch_tracked_values_are_reported_out_of_scope() {
    let base =
        "class Resource(val id: Int)\nfun sink(own value: Resource) {}\nfun maybe(): Int? = null\n";
    for (body, reason) in [
        (
            "val r = Resource(1)\n    val f = { sink(r) }",
            "lambda captures",
        ),
        (
            "val r = Resource(1)\n    var n = 0\n    val f = { n = n + 1 }",
            "lambda writes",
        ),
        (
            "val r = Resource(1)\n    val k = maybe() ?: return",
            "jump inside an expression",
        ),
    ] {
        let source = format!("{base}fun run() {{\n    {body}\n}}\n");
        let error = match project(&source, "run") {
            Ok(_) => panic!("{body} 应在范围外"),
            Err(error) => error,
        };
        assert!(error.contains(reason), "{body}: {error}");
    }
}

const PARTIAL: &str = include_str!(
    "../../../../crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko"
);
const FIELD_DURING: &str =
    include_str!("../../differential_cases/move-during-field-borrow-call.ko");
const IMMUTABLE: &str = include_str!("../../differential_cases/exclusive-call-immutable-owner.ko");
const WRITEBACK: &str = include_str!("../../differential_cases/owned-field-writeback.ko");
const FIELD_AFTER: &str = include_str!("../../differential_cases/field-move-read-after-consume.ko");

#[test]
fn partial_moves_stay_out_of_scope_instead_of_being_read() {
    // Guide 禁止部分移出；投影若把 `pair.first` 当作读取，就会在前端拒绝处给出通过。
    let error = project(PARTIAL, "fail").err().expect("部分移出应在范围外");
    assert!(error.contains("moves a component"), "{error}");
}

#[test]
fn field_borrows_hold_the_root_for_the_whole_call() {
    // `inspect(original.id, original)`：字段借用持续到调用结束，同一调用交付整根即冲突。
    assert_eq!(
        verdict(FIELD_DURING, "transfer").as_deref(),
        Some("LOAN_CONFLICT original")
    );
    // 不可变根上普通 class `var` 字段的独占借用（前端接受此例）：字段按 payload 规则可写（K2），
    // 不误判为对不可变根的独占借用。
    assert_eq!(verdict(WRITEBACK, "main"), None);
}

#[test]
fn diagnostic_spans_follow_the_frontend_conventions() {
    // 独占借用的主区间从 `&` 开始；读取已移出根的字段时标在字段名上。
    assert_eq!(
        verdict(IMMUTABLE, "transfer").as_deref(),
        Some("LOAN_IMMUTABLE &original")
    );
    assert_eq!(
        verdict(FIELD_AFTER, "fail").as_deref(),
        Some("LOAN_UNAVAILABLE second")
    );
}

#[test]
fn exclusive_access_through_components_or_borrowed_parameters_stays_out_of_scope() {
    // 前端对这些写法按字段可变性或借用形参的只读性拒绝（L0134/L0135）；根级模型不表达，
    // 投影必须报告范围外，而不是把 `&` 降为共享借用或把写入当作读取后接受。
    let base = "class Resource(var id: Int)\nclass Holder(var left: String, var right: String)\n\
value class Point(var x: Int, val r: Resource)\nfun bump(inout v: Int): Unit {}\n\
fun visit(inout target: String, borrow whole: Holder): Unit {}\n\
fun mutate(inout item: Resource): Unit {}\n\
fun two(inout a: Int, inout b: Int): Unit {}\nvalue class Pair(var x: Int)\n";
    // 可变根上 `var` 字段的独占借用已按字段投影（K1）：之后共享整根冲突（前端 L0135 `first`）。
    let source = format!(
        "{base}fun run() {{\n    var first = Holder(\"a\", \"b\")\n    visit(&first.right, first)\n}}\n"
    );
    assert_eq!(
        verdict(&source, "run").as_deref(),
        Some("LOAN_CONFLICT first")
    );
    // 字段与 Borrow 形参的可写性已建模（K2）：内联 value 的不可变根上 `var` 字段、Borrow 形参整根
    // 都不可写（前端 L0134 `&`）。
    for (signature, body, expected) in [
        (
            "",
            "val p = Point(1, Resource(0))\n    bump(&p.x)",
            "LOAN_IMMUTABLE &p.x",
        ),
        (
            "borrow input: Resource",
            "val keep = Resource(0)\n    mutate(&input)",
            "LOAN_IMMUTABLE &input",
        ),
    ] {
        let source = format!("{base}fun run({signature}) {{\n    {body}\n}}\n");
        assert_eq!(verdict(&source, "run").as_deref(), Some(expected), "{body}");
    }
    for (signature, body) in [
        (
            "borrow input: Resource",
            "val keep = Resource(0)\n    input.id = 2",
        ),
        ("", "val keep = Resource(0)\n    keep.id = 2"),
        // Copyable 值上的可变性与同一调用内的别名冲突（L0134/L0135）同样不由根级模型表达。
        ("", "val keep = Resource(0)\n    val n = 1\n    bump(&n)"),
        ("", "val keep = Resource(0)\n    var n = 1\n    two(&n, &n)"),
        (
            "",
            "val keep = Resource(0)\n    val q = Pair(1)\n    q.x += 1",
        ),
    ] {
        let source = format!("{base}fun run({signature}) {{\n    {body}\n}}\n");
        // 必须是投影自身的范围外原因，而不是源码有名称或类型错误。
        match project(&source, "run") {
            Ok(projection) => panic!("{body} 应在范围外，实际 tracked={}", projection.tracked),
            Err(error) => assert!(error.starts_with("general: "), "{body}: {error}"),
        }
    }
}

#[test]
fn intrinsic_operations_follow_the_guide_parameter_contracts() {
    // Guide 12：put 与 add 取得实参所有权，remove/get/contains 只借用 key，下标赋值是 put；
    // Guide 13：String.clone 只共享借用 receiver。期望值已与前端诊断逐例对照。
    let head = "fun use(borrow s: String): Unit {}\nfun run(own k: String, own v: String) {\n    ";
    let map = "var m = mutableMapOf<String, String>()\n    ";
    for (body, expected) in [
        (
            format!("{map}m.put(k, v)\n    use(k)"),
            Some("LOAN_UNAVAILABLE k"),
        ),
        (
            format!("{map}m.put(k, v)\n    use(v)"),
            Some("LOAN_UNAVAILABLE v"),
        ),
        (
            format!("{map}m[k] = v\n    use(v)"),
            Some("LOAN_UNAVAILABLE v"),
        ),
        (
            format!("{map}m.put(k.clone(), v)\n    val r = m.remove(k)\n    use(k)"),
            None,
        ),
        (
            "var l = mutableListOf<String>()\n    l.add(k)\n    use(k)".to_string(),
            Some("LOAN_UNAVAILABLE k"),
        ),
        (
            "val l = listOf(k, k)".to_string(),
            Some("MOVE_UNAVAILABLE k"),
        ),
        (
            "val c = k.clone()\n    use(k)\n    use(c)\n    use(v)".to_string(),
            None,
        ),
    ] {
        let source = format!("{head}{body}\n}}\n");
        assert_eq!(verdict(&source, "run").as_deref(), expected, "{body}");
    }
}

#[test]
fn inout_receivers_on_immutable_bindings_stay_out_of_scope() {
    // Guide 08：普通 class 的 val handle 可调用 Inout method，内核的 Inout 却要求可变根。
    let source = "class Counter(var n: Int) {\n    inout fun bump(): Unit { this.n = this.n + 1 }\n}\n\
fun run() {\n    val c = Counter(0)\n    c.bump()\n}\n";
    let error = project(source, "run")
        .err()
        .expect("不可变根上的 Inout receiver 应在范围外");
    assert!(
        error.contains("inout receiver on an immutable binding"),
        "{error}"
    );
}

#[test]
fn intrinsic_receivers_and_element_borrows_keep_their_modes() {
    // 期望值已与前端诊断逐例对照：内建容器的 Inout receiver 要求可变 place（L0134），
    // get/contains 只借用 key，insertAt 取得元素，元素下标借用整个容器根（L0135）。
    let head = "fun use(borrow s: String): Unit {}\n\
fun both(borrow s: String, inout l: MutableList<String>): Unit {}\n\
fun run(own k: String, own v: String) {\n    ";
    for (body, expected) in [
        (
            "val m = mutableMapOf<String, String>()\n    m.put(k, v)",
            Some("LOAN_IMMUTABLE m"),
        ),
        (
            "val l = mutableListOf<String>()\n    l.add(k)",
            Some("LOAN_IMMUTABLE l"),
        ),
        (
            "var m = mutableMapOf<String, Int>()\n    val x = m.get(k)\n    use(k)\n    use(v)",
            None,
        ),
        (
            "var m = mutableMapOf<String, Int>()\n    val c = m.contains(k)\n    use(k)\n    use(v)",
            None,
        ),
        (
            "var l = mutableListOf(k)\n    l.insertAt(0, v)\n    use(v)",
            Some("LOAN_UNAVAILABLE v"),
        ),
        (
            "var l = mutableListOf(k, v)\n    both(l[0], &l)",
            Some("LOAN_CONFLICT &l"),
        ),
    ] {
        let source = format!("{head}{body}\n}}\n");
        assert_eq!(verdict(&source, "run").as_deref(), expected, "{body}");
    }
    // 元素借用之后的实参再修改同一容器，两阶段求值未建模，报告范围外。
    let source = format!(
        "{head}var l = mutableListOf(k, v)\n    f(l[0], l.removeAt(0))\n}}\n\
fun f(borrow s: String, own t: String): Unit {{}}\n"
    );
    let error = project(&source, "run").err().expect("应在范围外");
    assert!(error.contains("reserved by the same call"), "{error}");
}

#[test]
fn expression_bodies_and_whole_container_handoffs_follow_the_frontend() {
    // 表达式体等价于 `return expression`；`consume()` 整体移交 Map（Guide 12），之后读取
    // `size` 时前端把诊断标在 receiver 上。期望值已与前端诊断逐例对照。
    let pre = "fun count(borrow m: Map<String, Int>): Unit {}\n";
    let map = "fun run(own k: String) {\n    var m = mutableMapOf<String, Int>()\n    m.put(k, 1)\n    val r = m.consume()\n    ";
    for (source, expected) in [
        (format!("{pre}{map}count(r)\n}}\n"), None),
        (format!("{pre}{map}val n = m.size\n}}\n"), Some("LOAN_UNAVAILABLE m")),
        (
            "fun run(own k: String) {\n    var l = mutableListOf(k)\n    val o = l\n    val n = l.size\n}\n".to_string(),
            Some("LOAN_UNAVAILABLE l"),
        ),
        ("fun run(own k: String): String = k\n".to_string(), None),
        (
            "fun run(own k: String): Int = two(k, k)\nfun two(own a: String, own b: String): Int = 1\n".to_string(),
            Some("MOVE_UNAVAILABLE k"),
        ),
    ] {
        assert_eq!(verdict(&source, "run").as_deref(), expected, "{source}");
    }
}

#[test]
fn moves_the_projection_cannot_express_stay_out_of_scope() {
    // 前端对这些写法报 L0130 / L0131；投影若把 `!!`、`?:` 当作读取或把形参交给 consume，
    // 内核就会接受。表达式体返回借用形参同样不能当作读取。
    let pre = "class R(val id: Int)\nfun take(own r: R): Unit {}\nclass P(val a: R, val b: R)\n";
    for (function, reason) in [
        (
            "fun run(own r: R?) { val p = P(r!!, r!!) }",
            "non-null or elvis",
        ),
        (
            "fun run(own r: R?) { take(r ?: R(1)) }",
            "non-null or elvis",
        ),
        (
            "fun run(own m: MutableMap<String, Int>) { val r = m.consume() }",
            "consume of a receiver other than an owned local",
        ),
    ] {
        let source = format!("{pre}{function}\n");
        match project(&source, "run") {
            Ok(projection) => panic!("{function} 应在范围外，tracked={}", projection.tracked),
            Err(error) => assert!(error.contains(reason), "{function}: {error}"),
        }
    }
    // 从 Borrow 形参移出由内核拒绝（K0 的 Shared 根，前端 L0133 `r`）。
    let source = format!("{pre}fun run(borrow r: R): R = r\n");
    assert_eq!(verdict(&source, "run").as_deref(), Some("MOVE_BORROWED r"));
    // 整数转换按值复制 receiver：读取已移出根的字段时，诊断与前端一样标在字段名上。
    let source =
        format!("{pre}fun run(own r: R): Long {{\n    take(r)\n    return r.id.toLong()\n}}\n");
    assert_eq!(
        verdict(&source, "run").as_deref(),
        Some("LOAN_UNAVAILABLE id")
    );
}

/// 借用返回探针的公共前缀；`view`、`pick`、`inner`、`v2` 的来源合同由前端核对。
const BORROW_RESULT: &str = "class R(val id: Int)\nclass H(val r: R, val n: R?, val l: List<R>)\n\
class W(val h: H)\nfun take(own r: R) {}\nfun view(h: H): borrow R from h = h.r\n\
fun pick(h: H, own t: R): borrow R from h = h.r\nfun inner(w: W): borrow H from w = w.h\n\
fun v2(a: H, b: H): borrow R from b = b.r\nfun viewn(h: H?): borrow H? from h = h\nfun cntH(h: H): Int = 1\nfun pickc(h: H, n: Int): borrow R from h = h.r\nfun useh(h: H) {}\nfun pickb(h: H, b: H): borrow R from h = h.r\n";

#[test]
fn borrowed_result_bodies_read_their_declared_source() {
    // 前端接受：返回值的根恰为 `from` 所指 Borrow 形参，或把该形参的稳定 place 交给被调函数
    // `from` 位置的借用调用。返回值只是对来源的共享读取，函数体其余部分照常投影。
    for function in [
        "fun f(h: H): borrow R from h { val t = R(2); take(t); return h.r }",
        "fun f(h: H, own t: R): borrow R from h = pick(h, t)",
        "fun f(h: H, c: Boolean): borrow R from h {\n    if (c) { return h.r }\n    val t = R(1)\n    take(t)\n    return view(h)\n}",
    ] {
        let source = format!("{BORROW_RESULT}{function}\n");
        assert_eq!(verdict(&source, "f"), None, "{function}");
    }
    for function in [
        "fun f(h: H): borrow R from h = view(h)",
        "fun f(h: H): borrow R from h = (view((h)))",
        "fun f(w: W): borrow R from w = view(w.h)",
        "fun f(r: R): borrow R from r = r",
        "fun f(h: H): borrow R? from h = h.n",
        "fun f(borrow h: H): borrow R from h = h.r",
        "fun f(r: R): borrow Int from r = r.id",
        "fun f(h: H?): borrow H? from h = viewn(h)",
        // 直线的表达式体中，借用调用作 owned 普通调用的实参，前端同样接受。
        "fun f(w: W, h: H): borrow R from h = pickc(h, cntH(inner(w)))",
    ] {
        let source = format!("{BORROW_RESULT}{function}\n");
        if let Err(error) = project(&source, "f") {
            panic!("{function} 应在范围内：{error}");
        }
    }
    // 前端在 `t` 上报 L0131：返回借用不改变函数体内的移动检查。
    for function in [
        "fun f(h: H, own t: R): borrow R from h { take(t); take(t); return h.r }",
        "fun f(h: H, own t: R): borrow R from h { take(t); return pick(h, t) }",
    ] {
        let source = format!("{BORROW_RESULT}{function}\n");
        let rejected = verdict(&source, "f").expect("内核应拒绝");
        assert!(rejected.ends_with(" t"), "{function}: {rejected}");
    }
}

#[test]
fn borrowed_results_without_a_proven_source_stay_out_of_scope() {
    // 前端以 L0162 或 L0164 拒绝这些返回：来源是局部、另一形参、遮蔽同名形参的局部、借用局部、
    // 需要可空转换、元素下标、内建 `size`、借用调用结果的成员、表达式内控制流、嵌套借用调用，
    // 或 Inout 形参（前端尚不支持其延续）。根级内核不表达来源合同，投影若把它们当作读取就会
    // 接受，必须报告范围外。
    for function in [
        "fun f(h: H): borrow R from h { val local = R(2); return local }",
        "fun f(a: H, b: H): borrow R from a = b.r",
        "fun f(a: H, b: H): borrow R from a = v2(a, b)",
        "fun f(h: H): borrow R from h { borrow val x = view(h); return x }",
        "fun f(inout h: H): borrow R from h { h = H(R(2), null, listOf()); return h.r }",
        "fun f(h: H): borrow R from h { val h = H(R(1), null, listOf()); return h.r }",
        "fun f(h: H): borrow R? from h = h.r",
        "fun f(h: H): borrow R from h = h.l[0]",
        "fun f(h: H): borrow R from h = view(h).r",
        "fun f(h: H, c: Boolean): borrow R from h = if (c) h.r else h.r",
        "fun f(w: W): borrow R from w = view(inner(w))",
        "fun f(h: H): borrow R from h { val g = H(R(1), null, listOf()); return view(g) }",
        "fun f(inout h: H): borrow R from h = h.r",
        "fun f(h: H): borrow Int from h = h.l.size",
        "fun f(h: H): borrow H? from h = viewn(h)",
    ] {
        let source = format!("{BORROW_RESULT}{function}\n");
        match project(&source, "f") {
            Ok(projection) => panic!("{function} 应在范围外，tracked={}", projection.tracked),
            Err(error) => assert!(error.starts_with("general: "), "{function}: {error}"),
        }
    }
}

#[test]
fn borrowed_call_results_outside_a_proven_return_stay_out_of_scope() {
    // 投影曾把借用调用的结果当作新值：前端对其绑定、交付、成员读取或作为其他借用调用的实参
    // 报 L0163/L0164，内核却接受。只有返回位置、来源已证明的那一个调用可以投影。
    for function in [
        "fun f(h: H, k: H): borrow R from h = pick(h, view(k))",
        "fun f(w: W, h: H): borrow R from h { val t = R(1); take(t); return pickb(h, inner(w)) }",
        "fun f(w: W, h: H): borrow R from h = pickb(h, inner(w))",
        "fun f(h: H, w: W): borrow R from h { val t = R(1); take(t); useh(inner(w)); return h.r }",
        "fun f(h: H): borrow R from h { val t = R(1); val s = pick(h, t).id; return h.r }",
        "fun f(h: H) { val t = R(1); val x = view(h); take(t) }",
        "fun f(h: H) { take(view(h)) }",
    ] {
        let source = format!("{BORROW_RESULT}{function}\n");
        match project(&source, "f") {
            Ok(projection) => panic!("{function} 应在范围外，tracked={}", projection.tracked),
            Err(error) => assert!(
                error.contains("borrowed call result"),
                "{function}: {error}"
            ),
        }
    }
}

#[test]
fn borrowed_call_arguments_hold_their_source_for_the_outer_call() {
    // 普通函数中借用调用的结果作 Borrow 实参时，前端让来源保持借用到外层调用结束。期望值与
    // 前端诊断逐例对照：`(码, 主区间在 `fun f` 之后的字节偏移)`，None 为双方接受。
    let pre = "class R(val id: Int)\nclass H(val r: R)\nfun take(own r: R) {}\n\
fun takeh(own h: H) {}\nfun look(r: R) {}\nfun both(r: R, own h: H) {}\n\
fun two(a: R, b: R) {}\nfun count(r: R): Int = 1\nfun view(h: H): borrow R from h = h.r\n\
fun pick(h: H, own t: R): borrow R from h = h.r\n";
    for (function, expected) in [
        ("fun f(own h: H) { look(view(h)); takeh(h) }", None),
        ("fun f(own h: H) { val n = count(view(h)); takeh(h) }", None),
        ("fun f(own h: H) { look((view((h)))); takeh(h) }", None),
        (
            "fun f(own h: H) { var g = h; look(view(g)); g = H(R(1)); takeh(g) }",
            None,
        ),
        // L0135：同一调用中借出来源后又交付整根，冲突标在后一个 `h`。
        (
            "fun f(own h: H) { both(view(h), h) }",
            Some(("LOAN_CONFLICT", 32)),
        ),
        // 两个操作数都只共享借用同一来源（前端接受）。
        ("fun f(own h: H) { two(view(h), view(h)); takeh(h) }", None),
        // L0131：内层借用调用读取已移出的来源。
        (
            "fun f(own h: H) { takeh(h); look(view(h)) }",
            Some(("LOAN_UNAVAILABLE", 38)),
        ),
        // L0131：内层借用调用交付了 `t`，外层再借用 `t`。
        (
            "fun f(own h: H, own t: R) { two(pick(h, t), t) }",
            Some(("LOAN_UNAVAILABLE", 44)),
        ),
    ] {
        let source = format!("{pre}{function}\n");
        let base = source.rfind("fun f").expect("测试函数");
        let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
        let actual = match check_flow(projection.input) {
            Ok(()) => None,
            Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
            Err(other) => panic!("{function}: {other:?}"),
        };
        assert_eq!(actual, expected, "{function}");
    }
    // L0131（`t` 在内层被交付后又被 take）由内核在 `t` 上拒绝；外层操作数再触及已保留的根仍在范围外。
    let moved = format!("{pre}fun f(own h: H, own t: R) {{ look(pick(h, t)); take(t) }}\n");
    assert!(verdict(&moved, "f").is_some_and(|v| v.ends_with(" t")));
    // 前端对此报 L0131：前面以 Own 保留的根再被后续操作数借用，投影报告范围外。
    // （两个操作数都只共享借用同一根的写法照常投影，见上表与 `general_shared_reserve`。）
    let source =
        format!("{pre}fun both2(own h: H, r: R) {{}}\nfun f(own h: H) {{ both2(h, view(h)) }}\n");
    let error = project(&source, "f").err().expect("应在范围外");
    assert!(error.contains("reserved by the same call"), "{error}");
    // 借用调用结果作为方法 receiver 时前端报 L0164，不按 Borrow 实参投影。
    let receiver = format!(
        "{}fun f(own h: H) {{ val n = view(h).describe(); takeh(h) }}\n",
        pre.replace(
            "class R(val id: Int)",
            "class R(val id: Int) {\n    fun describe(): Int = 1\n}"
        )
    );
    let error = project(&receiver, "f").err().expect("应在范围外");
    assert!(error.contains("borrowed call result"), "{error}");
}

#[test]
fn borrowed_call_arguments_only_hold_in_plain_call_argument_positions() {
    // 前端只在无 receiver 的一般调用实参处接受借用调用结果，且外层调用不能是运算符、条件或
    // 方法调用的操作数；内建操作的 receiver 与 key 同样报 L0163/L0164。这些写法投影报告范围外。
    let pre = "class R(val id: Int)\n\
class H(val r: R, val s: String, val m: Map<String, Int>, val rc: Rc<R>, val l: List<R>)\n\
class K(val id: Int) {\n\
    fun m(r: R) {}\n\
}\n\
fun takeh(own h: H) {}\n\
fun look(r: R) {}\n\
fun lookI(x: Int) {}\n\
fun two(a: R, b: R) {}\n\
fun mix(a: R, inout b: H) {}\n\
fun count(r: R): Int = 1\n\
fun vs(h: H): borrow String from h = h.s\n\
fun vr(h: H): borrow R from h = h.r\n\
fun vi(r: R): borrow Int from r = r.id\n\
fun vl(h: H): borrow List<R> from h = h.l\n\
fun vm(h: H): borrow Map<String, Int> from h = h.m\n\
fun vrc(h: H): borrow Rc<R> from h = h.rc\n\
fun pred(r: R): Boolean = true\n\
";
    for function in [
        "fun f(own h: H) { val c = vs(h).clone(); takeh(h) }",
        "fun f(own h: H) { val c = vm(h).get(\"k\") }",
        "fun f(own h: H) { val c = vm(h).contains(\"k\") }",
        "fun f(own h: H) { val c = vrc(h).share() }",
        "fun f(own h: H, m: Map<String, Int>) { val c = m.contains(vs(h)) }",
        "fun f(own h: H, m: Map<String, Int>) { val c = m.get(vs(h)) }",
        "fun f(own h: H) { var m = mutableMapOf<String, Int>(); m.remove(vs(h)); takeh(h) }",
        "fun f(own h: H) { var xs = mutableListOf<Int>(); xs.insertAt(vi(h.r), 3) }",
        "fun f(own h: H) { val b = count(vr(h)) == 1; takeh(h) }",
        "fun f(own h: H) { val b = count(vr(h)) + 1 }",
        "fun f(own h: H) { val b = 1 + count(vr(h)) }",
        "fun f(own h: H) { val b = !(count(vr(h)) > 0) }",
        "fun f(own h: H, k: K) { k.m(vr(h)); takeh(h) }",
        "fun f(own h: H) { if (pred(vr(h))) { takeh(h) } }",
        "fun f(own h: H) { while (pred(vr(h))) { } ; takeh(h) }",
        "fun f(own h: H) { if (count(vr(h)) > 0) { takeh(h) } }",
    ] {
        let source = format!("{pre}{function}\n");
        match project(&source, "f") {
            Ok(projection) => panic!("{function} 应在范围外，tracked={}", projection.tracked),
            Err(error) => assert!(error.starts_with("general: "), "{function}: {error}"),
        }
    }
    // 前端接受：插值、整数转换的 receiver、赋值右侧、另一调用的实参与具名实参换序。
    for function in [
        "fun f(own h: H) { val s = \"${count(vr(h))}\"; takeh(h) }",
        "fun f(own h: H) { val b = count(vr(h)).toLong(); takeh(h) }",
        "fun f(own h: H) { var n = 0; n = count(vr(h)); takeh(h) }",
        "fun f(own h: H) { lookI(count(vr(h))); takeh(h) }",
        "fun f(own h: H, own g: H) { two(b = vr(h), a = vr(g)); takeh(h); takeh(g) }",
    ] {
        let source = format!("{pre}{function}\n");
        assert_eq!(verdict(&source, "f"), None, "{function}");
    }
    // L0135：借出 `g` 的同一调用中再独占借用 `g`，双方都标在 `&`。
    let source = format!("{pre}fun f(own h: H) {{ var g = h; mix(vr(g), &g) }}\n");
    assert_eq!(verdict(&source, "f").as_deref(), Some("LOAN_CONFLICT &g"));
}

#[test]
fn borrowed_call_arguments_require_a_straight_line_function() {
    // 前端只在整个函数没有 if、when、return、二元运算与循环时接受借用调用结果作实参（L0164）；
    // 被整体跳过的表达式 if 与 lambda 中的借用调用同样会被前端按用途拒绝（L0163/L0164）。
    let pre = "class R(val id: Int)\n\
class H(val r: R, val s: String, val m: Map<String, Int>, val rc: Rc<R>, val l: List<R>)\n\
class K(val id: Int) {\n\
    fun m(r: R) {}\n\
}\n\
fun takeh(own h: H) {}\n\
fun look(r: R) {}\n\
fun lookI(x: Int) {}\n\
fun two(a: R, b: R) {}\n\
fun mix(a: R, inout b: H) {}\n\
fun count(r: R): Int = 1\n\
fun vs(h: H): borrow String from h = h.s\n\
fun vr(h: H): borrow R from h = h.r\n\
fun vi(r: R): borrow Int from r = r.id\n\
fun vl(h: H): borrow List<R> from h = h.l\n\
fun vm(h: H): borrow Map<String, Int> from h = h.m\n\
fun vrc(h: H): borrow Rc<R> from h = h.rc\n\
fun cnt(s: String): Int = 1\n\
fun vsi(s: String): borrow String from s = s\n\
";
    for function in [
        "fun f(own h: H) { look(vr(h)); val b = 1 + 2; takeh(h) }",
        "fun f(own h: H) { look(vr(h)); return }",
        "fun f(own h: H, c: Boolean) { look(vr(h)); while (c) { }; takeh(h) }",
        "fun f(own h: H) { look(vr(h)); loop { break }; takeh(h) }",
        "fun f(own h: H): Int { val n = count(vr(h)); takeh(h); return n }",
        "fun f(own h: H, c: Boolean) { if (c) { look(vr(h)) }; takeh(h) }",
        "fun f(own h: H) { for (x in listOf(count(vr(h)))) { }; takeh(h) }",
        "fun f(own h: H, c: Boolean) { val n = if (c) vsi(\"a\") else \"b\"; takeh(h) }",
        "fun f(own h: H, c: Boolean) { val n = if (c) 1 else cnt(vsi(\"a\")); takeh(h) }",
        "fun f(own h: H) { val g = { val x = vsi(\"a\"); 1 }; takeh(h) }",
    ] {
        let source = format!("{pre}{function}\n");
        match project(&source, "f") {
            Ok(projection) => panic!("{function} 应在范围外，tracked={}", projection.tracked),
            Err(error) => assert!(
                error.contains("borrowed call result"),
                "{function}: {error}"
            ),
        }
    }
    // 前端接受：直线函数体、表达式体，以及不属于阻断项的前缀 `!`。
    for function in [
        "fun f(own h: H) { look(vr(h)); takeh(h) }",
        "fun f(own h: H): Int = count(vr(h))",
        "fun f(own h: H, c: Boolean) { look(vr(h)); val b = !c; takeh(h) }",
    ] {
        let source = format!("{pre}{function}\n");
        assert_eq!(verdict(&source, "f"), None, "{function}");
    }
}

#[test]
fn borrowed_call_arguments_follow_the_frontend_admission_details() {
    // 前端 `borrow_call_argument` 的其余条件（L0164）：外层调用内的一元负号、内层调用的 Inout
    // 实参、需要可空转换的形参，以及函数值调用。只差这些条件之一的写法必须报告范围外。
    let pre = "class R(val id: Int)\n\
class H(val r: R, val s: String, val m: Map<String, Int>, val rc: Rc<R>, val l: List<R>)\n\
class K(val id: Int) {\n\
    fun m(r: R) {}\n\
}\n\
fun takeh(own h: H) {}\n\
fun look(r: R) {}\n\
fun lookI(x: Int) {}\n\
fun two(a: R, b: R) {}\n\
fun mix(a: R, inout b: H) {}\n\
fun count(r: R): Int = 1\n\
fun vs(h: H): borrow String from h = h.s\n\
fun vr(h: H): borrow R from h = h.r\n\
fun vi(r: R): borrow Int from r = r.id\n\
fun vl(h: H): borrow List<R> from h = h.l\n\
fun vm(h: H): borrow Map<String, Int> from h = h.m\n\
fun vrc(h: H): borrow Rc<R> from h = h.rc\n\
fun cnt(s: String): Int = 1\n\
fun vsi(s: String): borrow String from s = s\n\
fun count2(r: R, n: Int): Int = 1\n\
fun vio(h: H, inout n: Int): borrow R from h = h.r\n\
fun lookn(r: R?) {}\n\
fun vio2(h: H, inout g: H): borrow R from h = h.r\n\
";
    for function in [
        "fun f(own h: H) { val n = count2(vr(h), -1); takeh(h) }",
        "fun f(own h: H) { var k = 1; look(vio(h, &k)); takeh(h) }",
        "fun f(own h: H) { lookn(vr(h)); takeh(h) }",
        "fun f(own h: H, g: (R) -> Unit) { g(vr(h)); takeh(h) }",
        "fun f(own h: H, own k: H) { var g = k; look(vio2(h, &g)); takeh(h); takeh(g) }",
    ] {
        let source = format!("{pre}{function}\n");
        if let Ok(projection) = project(&source, "f") {
            panic!("{function} 应在范围外，tracked={}", projection.tracked);
        }
    }
    let source = format!("{pre}fun f(own h: H) {{ val n = count2(vr(h), 1); takeh(h) }}\n");
    assert_eq!(verdict(&source, "f"), None);
}

#[test]
fn borrowed_call_arguments_need_an_owned_outer_call_and_a_shared_root() {
    // 前端 L0164：外层调用自身返回借用（其实参中的借用调用不放行）、来源根为 Inout 形参
    // （独占绑定），以及下标中的借用调用。这些写法必须报告范围外。
    let pre = "class R(val id: Int)\n\
class H(val r: R, val s: String, val n: Int, val l: List<Int>, val rs: List<R>)\n\
fun takeh(own h: H) {}\n\
fun look(r: R) {}\n\
fun lookI(x: Int) {}\n\
fun lookL(l: List<Int>) {}\n\
fun count(r: R): Int = 1\n\
fun vr(h: H): borrow R from h = h.r\n\
fun vi(r: R): borrow Int from r = r.id\n\
fun pk(h: H, r: R): borrow R from h = h.r\n\
fun pkI(h: H, n: Int): borrow R from h = h.r\n\
fun cnt2(a: R, b: R): Int = 1\n\
fun vn(x: Int): borrow Int from x = x\n\
";
    for function in [
        "fun f(own h: H, own k: H) { look(pk(h, vr(k))); takeh(h); takeh(k) }",
        "fun f(own h: H, own k: H) { val n = count(pk(h, vr(k))); takeh(h); takeh(k) }",
        "fun f(own h: H, own k: H) { look(pkI(h, vi(k.r))); takeh(k); takeh(h) }",
        "fun f(inout h: H, own k: H) { look(vr(h)); takeh(k) }",
        "fun f(inout h: H) { lookI(vi(h.r)) }",
        "fun f(own h: H, n: Int) { lookI(h.l[vn(n)]); takeh(h) }",
    ] {
        let source = format!("{pre}{function}\n");
        if let Ok(projection) = project(&source, "f") {
            panic!("{function} 应在范围外，tracked={}", projection.tracked);
        }
    }
    let source = format!("{pre}fun f(own h: H, n: Int) {{ lookI(vn(n)); takeh(h) }}\n");
    assert_eq!(verdict(&source, "f"), None);
}
