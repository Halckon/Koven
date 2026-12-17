//! 通用投影：写入（字段级 place 提案 K5）。跟踪槽一级 Copyable 字段的赋值 `r.f = v` 与 Copyable 跟踪槽的
//! 整值赋值投影为 `Op::Write`：可写性按字段可写规则与根判定（L0134，先于其余判定），与持有中的借用
//! 局部冲突（L0135），根须可用（L0131）。赋值目标及字段赋值目标的根是独占位置，其中的 Copyable 局部
//! 与形参建跟踪槽。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为前端诊断；偏移
//! 从 `fun f` 起算，None 为双方接受。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val id: Int)\n\
class C(var n: Int, val k: Int, var r: R)\n\
class H(var c: C)\n\
value class V(var a: Int, val b: Int)\n\
fun take(own c: C) {}\n\
fun look(c: C) {}\n\
fun lookn(n: Int) {}\n\
fun two(inout a: Int, b: Int) {}\n\
fun takev(own v: V) {}\n\
fun lookv(v: V) {}\n\
class L(var xs: MutableList<Int>, var n: Int)\n\
fun bumpr(inout r: IntRange) {}\n\
fun lookr(r: IntRange) {}\n\
class G(val r: R, var s: R)\n\
fun lookrr(r: R) {}\n\
fun bumprr(inout r: R) {}\n\
fun eat(own r: R): Int = 1\n\
class HW(var v: V, val k: V)\n\
value class W(var v: V, var c: C)\n\
class H3(var h: H)\n\
fun lookh(h: H) {}\n\
class HL(var l: L)\n";

const C: &str = "val c = C(1, 2, R(1));";

/// 内核结论（拒绝码与相对 `fun f` 的偏移，None 为接受）与跟踪槽数。
type Projected = (Option<(&'static str, usize)>, usize);

fn projected(function: &str) -> Result<Projected, String> {
    let source = format!("{PRE}{}\n", function.replace("$C", C));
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
fn a_field_write_needs_a_writable_field() {
    for (function, expected) in [
        // 普通 class 的 `var` 字段：根能力不是 Shared 即可写。
        ("fun f() { $C c.n = 5 }", None),
        ("fun f(own c: C) { c.n = 5 }", None),
        ("fun f(inout c: C) { c.n = 5 }", None),
        ("fun f() { $C c.n += 1 }", None),
        ("fun f() { $C c.n = c.n + 1 }", None),
        ("fun f() { $C while (c.n < 3) { c.n = c.n + 1 } }", None),
        // 内联 value 的 `var` 字段：根须可变；复制给 Own 形参不移出。
        ("fun f() { var v = V(1, 2); v.a = 3 }", None),
        ("fun f(inout v: V) { v.a = 3 }", None),
        ("fun f() { var v = V(1, 2); takev(v); v.a = 3 }", None),
        ("fun f() { var v = V(1, 2); v.a += v.b }", None),
        // L0134：Borrow（含省略模式）形参、`val` 字段、内联 value 的不可变根。
        ("fun f(c: C) { c.n = 5 }", Some(("LOAN_IMMUTABLE", 14))),
        (
            "fun f(borrow c: C) { c.n = 5 }",
            Some(("LOAN_IMMUTABLE", 21)),
        ),
        ("fun f() { $C c.k = 5 }", Some(("LOAN_IMMUTABLE", 33))),
        (
            "fun f() { val v = V(1, 2); v.a = 3 }",
            Some(("LOAN_IMMUTABLE", 27)),
        ),
        (
            "fun f() { var v = V(1, 2); v.b = 3 }",
            Some(("LOAN_IMMUTABLE", 27)),
        ),
        ("fun f(v: V) { v.a = 3 }", Some(("LOAN_IMMUTABLE", 14))),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_whole_copyable_write_needs_a_mutable_root() {
    for (function, expected) in [
        ("fun f(inout x: Int) { x = 1 }", None),
        ("fun f(inout x: Int) { x += 1 }", None),
        ("fun f(inout v: V) { v = V(1, 2) }", None),
        ("fun f() { var n = 1; n = 2 }", None),
        // L0134：Borrow 与 Own 形参、`val` 局部。
        ("fun f(x: Int) { x = 1 }", Some(("LOAN_IMMUTABLE", 16))),
        ("fun f(own x: Int) { x = 1 }", Some(("LOAN_IMMUTABLE", 20))),
        ("fun f(v: V) { v = V(1, 2) }", Some(("LOAN_IMMUTABLE", 14))),
        ("fun f() { val n = 1; n = 2 }", Some(("LOAN_IMMUTABLE", 21))),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_write_needs_an_available_root_and_leaves_it_available() {
    for (function, expected) in [
        ("fun f() { $C look(c); c.n = 5; look(c) }", None),
        ("fun f(): Int { $C c.n = 5; return c.n }", None),
        (
            "fun f() { var c = C(1, 2, R(1)); c.n = 5; c = C(2, 3, R(2)); c.n = 6 }",
            None,
        ),
        // L0131 `c.n`：根已移出。
        (
            "fun f() { $C take(c); c.n = 5 }",
            Some(("LOAN_UNAVAILABLE", 42)),
        ),
        (
            "fun f() { $C val d = c; c.n = 5 }",
            Some(("LOAN_UNAVAILABLE", 44)),
        ),
        (
            "fun f() { $C c.n = 5; take(c); c.n = 6 }",
            Some(("LOAN_UNAVAILABLE", 51)),
        ),
        // L0131 `c`：只在一个分支中移出。
        (
            "fun f() { $C if (true) { c.n = 5 } else { take(c) }; look(c) }",
            Some(("LOAN_UNAVAILABLE", 78)),
        ),
        // L0134 `c.k`：可写性先于可用性。
        (
            "fun f() { $C take(c); c.k = 5 }",
            Some(("LOAN_IMMUTABLE", 42)),
        ),
        (
            "fun f() { val v = V(1, 2); takev(v); v.a = 3 }",
            Some(("LOAN_IMMUTABLE", 37)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_write_conflicts_with_a_whole_root_borrow_local() {
    for (function, expected) in [
        ("fun f() { $C borrow val x = c; look(x); c.n = 5 }", None),
        // 借用局部借字段时只与同一字段的写入冲突（持有表按字段记录）：前端接受与 L0135 `c.n`。
        ("fun f() { $C borrow val x = c.k; c.n = 5; lookn(x) }", None),
        (
            "fun f() { $C borrow val x = c.n; c.n = 5; lookn(x) }",
            Some(("LOAN_CONFLICT", 53)),
        ),
        (
            "fun f() { val l = L(mutableListOf<Int>(), 0); for (x in l.xs) { l.n = x } }",
            None,
        ),
        // L0135 `c.n`：整根借用局部的派生。
        (
            "fun f() { $C borrow val x = c; borrow val y = x; c.n = 5; look(y) }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        // L0135：借用局部持有期间写入其根的字段或 Copyable 根整值。
        (
            "fun f() { $C borrow val x = c; c.n = 5; look(x) }",
            Some(("LOAN_CONFLICT", 51)),
        ),
        (
            "fun f() { var v = V(1, 2); borrow val w = v; v.a = 3; lookv(w) }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        (
            "fun f() { var n = 1; borrow val x = n; n = 2; lookn(x) }",
            Some(("LOAN_CONFLICT", 39)),
        ),
        (
            "fun f(inout x: Int) { borrow val y = x; x = 2; lookn(y) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
        // L0134：可写性先于借用冲突。
        (
            "fun f(c: C) { borrow val x = c; c.n = 5; look(x) }",
            Some(("LOAN_IMMUTABLE", 32)),
        ),
        (
            "fun f() { $C borrow val x = c; c.k = 5; look(x) }",
            Some(("LOAN_IMMUTABLE", 51)),
        ),
        (
            "fun f(x: Int) { borrow val y = x; x = 2; lookn(y) }",
            Some(("LOAN_IMMUTABLE", 34)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn unprojectable_writes_stay_out_of_scope() {
    for (function, reason) in [
        // 移动专属字段的右值跨块或形成 lambda（SPEC-1007）：右值与目标都出错时前端只报右值，内核只在
        // 同块中识别右值的拒绝。
        (
            "fun f(b: Boolean, own x: R) { $C c.r = if (b) { x } else { R(1) } }",
            "move-only field write with a branching value",
        ),
        (
            "fun f() { $C c.r = { R(1) }() }",
            "move-only field write with a branching value",
        ),
        // 前端接受：调用实参求值之中的写入。
        (
            "fun f() { $C lookn(if (true) { c.n = 1; 0 } else { 0 }) }",
            "writes inside a call argument",
        ),
        // 前端接受与 L0135 `x`：右值是借用局部，读取须延续其持有。
        (
            "fun f(inout x: Int) { borrow val y = x; $C c.n = y; x = 2 }",
            "stores a borrow local",
        ),
        (
            "fun f(inout x: Int) { borrow val y = x; x = y }",
            "stores a borrow local",
        ),
        // L0133 `y`：从借用局部提取（根为 Borrow 形参或跟踪槽）。
        (
            "fun f(x: C?) { borrow val y = x; val d = y!!; look(d) }",
            "consumes a borrow local",
        ),
        (
            "fun f() { val c: C? = C(1, 2, R(1)); borrow val y = c; val d = y!!; look(d) }",
            "consumes a borrow local",
        ),
        // 多级字段链的可写规则与一级字段自身的规则不同（SPEC-1015）：L0134 `h.c.k`、前端接受。
        (
            "fun f() { val h = H(C(1, 2, R(1))); h.c.k = 5 }",
            "nested field write with a different writability",
        ),
        (
            "fun f() { val x = W(V(1, 2), C(1, 2, R(1))); x.c.n = 5 }",
            "nested field write with a different writability",
        ),
        // 前端接受：持有中的借用来源比一级字段更深，前端按完整路径判定不重叠（SPEC-1015）。
        (
            "fun f() { val h = H(C(1, 2, R(1))); borrow val y = h.c.r; h.c.n = 5; lookrr(y) }",
            "nested field write under a deeper borrow",
        ),
        (
            "fun f() { val h = HL(L(mutableListOf(1), 0)); for (x in h.l.xs) { h.l.n = x } }",
            "nested field write under a deeper borrow",
        ),
    ] {
        let error = projected(function).expect_err(function);
        assert!(error.contains(reason), "{function}: {error}");
    }
}

#[test]
fn nullable_extraction_of_written_locals_is_judged() {
    // Guide 09：`?:`、`!!` 整体消费移动专属 owner（剩余分组 4）；重新赋值后可再用。期望值经前端核对。
    for (function, expected) in [
        (
            "fun f() { var c: C? = C(1, 2, R(1)); val d = c ?: C(1, 2, R(1)); c = null }",
            None,
        ),
        (
            "fun f() { var c: C? = C(1, 2, R(1)); val d = c!!; look(c!!) }",
            Some(("MOVE_UNAVAILABLE", 55)),
        ),
        // L0133 `c`：从 Borrow 形参提取。
        (
            "fun f(c: C?) { val d = c!!; look(d) }",
            Some(("MOVE_BORROWED", 23)),
        ),
        (
            "fun f(borrow c: C?) { val d = c ?: C(1, 2, R(1)); look(d) }",
            Some(("MOVE_BORROWED", 30)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn copies_of_a_written_copyable_local_stay_in_scope() {
    // 赋值目标建槽后，Copyable 局部的其余用法仍是复制。新上下文复审发现：`for` 的 Copyable 来源
    // （`IntRange`）原先开启持续整个循环的借用，循环体内写入其根被误拒；`?:`、`!!` 的 Copyable
    // 操作数原先报告范围外。前端均接受。
    for function in [
        "fun f() { var r = 0..3; for (i in r) { r = 0..1 } }",
        "fun f() { var r = 0..3; for (i in r) { bumpr(&r) } }",
        "fun f() { var r = 0..3; for (i in r) { lookn(i) }; r = 0..1; lookr(r) }",
        "fun f() { var q: Int? = 1; val z = q ?: 3; q = 2 }",
        "fun f() { var q: Int? = 1; val z = q!!; q = 2 }",
        "fun f() { var n: Int? = 1; val m = n ?: 2; n = 3; lookn(m) }",
        "fun f() { var n: Int? = 1; lookn(n!!); n = 2 }",
    ] {
        assert_eq!(judged(function), None, "{function}");
    }
}

#[test]
fn a_move_only_field_write_consumes_its_value() {
    // SPEC-1007：移动专属字段的写入与 Copyable 字段相同（可写、无借用冲突、根可用，不改变可用性）：
    // 分量从不单独移出（L0132），字段不会单独不可用，旧值的回收不影响所有权判定。右值先被移入字段。
    for (function, expected) in [
        ("fun f() { $C c.r = R(2) }", None),
        ("fun f() { $C c.r = R(2); look(c) }", None),
        ("fun f(own c: C) { c.r = R(2); take(c) }", None),
        ("fun f(inout c: C) { c.r = R(2) }", None),
        ("fun f() { $C bumprr(&c.r); c.r = R(3) }", None),
        // L0134：Borrow 形参的字段、`val` 字段。
        ("fun f(c: C) { c.r = R(2) }", Some(("LOAN_IMMUTABLE", 14))),
        (
            "fun f() { val g = G(R(1), R(2)); g.r = R(3) }",
            Some(("LOAN_IMMUTABLE", 33)),
        ),
        // L0131 `c.r`：根已移出（含只在一个分支中移出）。
        (
            "fun f() { $C take(c); c.r = R(2) }",
            Some(("LOAN_UNAVAILABLE", 42)),
        ),
        (
            "fun f(c: Boolean) { val d = C(1, 2, R(1)); if (c) { take(d) }; d.r = R(2) }",
            Some(("LOAN_UNAVAILABLE", 63)),
        ),
        // L0131 `r`：右值被移入字段。
        (
            "fun f() { $C val r = R(5); c.r = r; lookrr(r) }",
            Some(("LOAN_UNAVAILABLE", 63)),
        ),
        (
            "fun f() { $C val r = R(5); c.r = r; c.r = r }",
            Some(("MOVE_UNAVAILABLE", 62)),
        ),
        (
            "fun f(own r: R) { $C c.r = r; lookrr(r) }",
            Some(("LOAN_UNAVAILABLE", 57)),
        ),
        // L0133 `r`：从 Borrow 形参移出。
        ("fun f(r: R) { $C c.r = r }", Some(("MOVE_BORROWED", 43))),
        // L0135 `c.r`：借用局部持有期间写入同一字段。
        (
            "fun f() { $C borrow val y = c.r; c.r = R(3); lookrr(y) }",
            Some(("LOAN_CONFLICT", 53)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_rejected_right_hand_side_skips_the_target_check() {
    // SPEC-1007：右值求值中已有诊断的赋值，前端不再检查其目标（`finish_assignment`），只报右值；目标
    // 不可写（L0134）或与借用局部冲突（L0135）不报。Copyable 字段写入原先即为区间不同。
    for (function, expected) in [
        (
            "fun f(c: C, own x: R) { eat(x); c.n = eat(x) }",
            Some(("MOVE_UNAVAILABLE", 42)),
        ),
        (
            "fun f(c: C, own x: R) { eat(x); c.r = x }",
            Some(("MOVE_UNAVAILABLE", 38)),
        ),
        ("fun f(c: C, x: R) { c.r = x }", Some(("MOVE_BORROWED", 26))),
        (
            "fun f(own x: R) { $C borrow val y = c.r; eat(x); c.r = x; lookrr(y) }",
            Some(("MOVE_UNAVAILABLE", 75)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_nested_field_write_is_judged_on_its_first_level_field() {
    // SPEC-1015：多级字段链 `r.f1…fn = v` 的可写性（前端 `is_mutable_place`）在链的有效规则与一级字段
    // `f1` 自身的规则相同时，投影为对 `f1` 的写入；冲突与可用性同样按 `f1` 判定。
    for (function, expected) in [
        // 容器为普通 class：只要求根不是 Shared。
        ("fun f() { val h = H(C(1, 2, R(1))); h.c.n = 5 }", None),
        ("fun f(inout h: H) { h.c.n = 5 }", None),
        (
            "fun f() { val t = H3(H(C(1, 2, R(1)))); t.h.c.n = 5 }",
            None,
        ),
        (
            "fun f() { val h = H(C(1, 2, R(1))); h.c.n = h.c.n + 1 }",
            None,
        ),
        ("fun f() { val h = H(C(1, 2, R(1))); (h.c).n = 5 }", None),
        (
            "fun f(b: Boolean) { val h = H(C(1, 2, R(1))); if (b) { h.c.n = 5 }; lookh(h) }",
            None,
        ),
        ("fun f(h: H) { h.c.n = 5 }", Some(("LOAN_IMMUTABLE", 14))),
        // 内联 value 容器：沿链向上直到 class 容器或根。
        ("fun f() { val w = HW(V(1, 2), V(3, 4)); w.v.a = 3 }", None),
        ("fun f(w: HW) { w.v.a = 3 }", Some(("LOAN_IMMUTABLE", 15))),
        (
            "fun f() { val w = HW(V(1, 2), V(3, 4)); w.k.a = 3 }",
            Some(("LOAN_IMMUTABLE", 40)),
        ),
        (
            "fun f() { var x = W(V(1, 2), C(1, 2, R(1))); x.v.a = 3 }",
            None,
        ),
        (
            "fun f() { val x = W(V(1, 2), C(1, 2, R(1))); x.v.a = 3 }",
            Some(("LOAN_IMMUTABLE", 45)),
        ),
        // L0135：与根或一级字段上持有中的借用局部冲突；L0131：根已移出。
        (
            "fun f() { val h = H(C(1, 2, R(1))); borrow val y = h; h.c.n = 5; lookh(y) }",
            Some(("LOAN_CONFLICT", 54)),
        ),
        (
            "fun f() { val h = H(C(1, 2, R(1))); borrow val y = h.c; h.c.n = 5; look(y) }",
            Some(("LOAN_CONFLICT", 56)),
        ),
        (
            "fun f() { val h = H(C(1, 2, R(1))); val g = h; h.c.n = 5 }",
            Some(("LOAN_UNAVAILABLE", 47)),
        ),
        // 更深来源的借用已关闭。
        (
            "fun f() { val h = H(C(1, 2, R(1))); borrow val y = h.c.r; lookrr(y); h.c.n = 5 }",
            None,
        ),
        // 移动专属的末级字段：右值被移入。
        ("fun f() { val h = H(C(1, 2, R(1))); h.c.r = R(2) }", None),
        (
            "fun f(own x: R) { val h = H(C(1, 2, R(1))); h.c.r = x; lookrr(x) }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
