//! 跨语句借用 P2：`borrow val` 借用局部的投影。期望值与固定前端（`analyze_basic_unit_ownership`）
//! 逐例对照，注释为前端诊断（码、主区间文本）；偏移从 `fun f` 起算，None 为双方接受。
//! L0135 对应内核 `LOAN_CONFLICT`，L0131 对应 `LOAN_UNAVAILABLE`。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val id: Int)\nclass H(val r: R)\nfun takeh(own h: H) {}\n\
fun look(r: R) {}\nfun lookh(h: H) {}\nfun view(h: H): borrow R from h = h.r\n\
fun both(r: R, own h: H) {}\nfun take(own r: R) {}\n\
fun vw2(h: H, own g: H): borrow R from h = h.r\n\
fun takel(own xs: MutableList<R>) {}\n";

/// 首个拒绝的码与相对 `fun f` 的偏移；范围外时 panic。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    // 每例都有被跟踪的 owned 根，判定来自内核而非“无槽即接受”。
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn borrow_locals_end_where_the_frontend_ends_them() {
    // 直线块在最后使用之后结束（b1、n1、i1、w2）；块中有任何非直线语句时持有到作用域退出，
    // 包括借用声明之前的语句（pre、l4）与块尾的 `return`（r2、ib）。
    for (function, expected) in [
        // b0
        (
            "fun f(own h: H) { borrow val x = h; lookh(x); takeh(h) }",
            None,
        ),
        // b0b
        (
            "fun f(own h: H) { borrow val x = h.r; look(x); takeh(h) }",
            None,
        ),
        // b1
        (
            "fun f(own h: H) { borrow val x = view(h); look(x); takeh(h) }",
            None,
        ),
        // b2: L0135 "h" @48
        (
            "fun f(own h: H) { borrow val x = view(h); takeh(h); look(x) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        // m1
        ("fun f(own h: H) { borrow val x = view(h); takeh(h) }", None),
        // ow
        (
            "fun f(own h: H) { borrow val x = view(h); takeh(h) ; val g = 1 }",
            None,
        ),
        // lv
        (
            "fun f(own h: H) { borrow val x = view(h); val n = x.id; takeh(h); val m = n }",
            None,
        ),
        // n1
        (
            "fun f(own h: H) { borrow val x = view(h); borrow val y = x; look(y); takeh(h) }",
            None,
        ),
        // n2: L0135 "h" @66
        (
            "fun f(own h: H) { borrow val x = view(h); borrow val y = x; takeh(h); look(y) }",
            Some(("LOAN_CONFLICT", 66)),
        ),
        // n3
        (
            "fun f(own h: H) { borrow val x = view(h); borrow val y = view(h); look(x); look(y); takeh(h) }",
            None,
        ),
        // pre: L0135 "h" @82
        (
            "fun f(own h: H, c: Boolean) { if (c) { } ; borrow val x = view(h); look(x); takeh(h) }",
            Some(("LOAN_CONFLICT", 82)),
        ),
        // i1
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x); takeh(h) } }",
            None,
        ),
        // i2
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x) } else { takeh(h) ; return }; takeh(h) }",
            None,
        ),
        // i3
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); if (c) { look(x) } }",
            None,
        ),
        // i4: L0135 "h" @91
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x); if (c) { } ; takeh(h) } }",
            Some(("LOAN_CONFLICT", 91)),
        ),
        // i5: L0135 "h" @97
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); if (c) { look(x) } else { look(x) }; takeh(h) }",
            Some(("LOAN_CONFLICT", 97)),
        ),
        // i6
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x) }; if (c) { takeh(h) } }",
            None,
        ),
        // i7: L0135 "h" @89
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); if (c) { look(x) }; takeh(h) } }",
            Some(("LOAN_CONFLICT", 89)),
        ),
        // i8
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x) } ; takeh(h) }",
            None,
        ),
        // i9: L0135 "h" @78
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); if (c) { look(x); takeh(h) } }",
            Some(("LOAN_CONFLICT", 78)),
        ),
        // ia
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x); return }; takeh(h) }",
            None,
        ),
        // ib: L0135 "h" @78
        (
            "fun f(own h: H, c: Boolean) { if (c) { borrow val x = view(h); look(x); takeh(h); return }; takeh(h) }",
            Some(("LOAN_CONFLICT", 78)),
        ),
        // w1: L0135 "h" @95
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); when { c -> look(x); else -> {} }; takeh(h) }",
            Some(("LOAN_CONFLICT", 95)),
        ),
        // w2
        (
            "fun f(own h: H, c: Boolean) { when { c -> { borrow val x = view(h); look(x) }; else -> {} }; takeh(h) }",
            None,
        ),
        // w3
        (
            "fun f(own h: H, c: Boolean) { when { c -> { borrow val x = view(h); look(x); takeh(h) }; else -> {} } }",
            None,
        ),
        // w4: L0135 "h" @94
        (
            "fun f(own h: H, c: Boolean) { when { c -> { borrow val x = view(h); if (c) { look(x) }; takeh(h) }; else -> {} } }",
            Some(("LOAN_CONFLICT", 94)),
        ),
        // w5
        (
            "fun f(own h: H, c: Boolean) { when { c -> { borrow val x = view(h); look(x) }; else -> { takeh(h); return } }; takeh(h) }",
            None,
        ),
        // w6: L0135 "h" @81
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); when { c -> takeh(h); else -> {} } }",
            Some(("LOAN_CONFLICT", 81)),
        ),
        // l1: L0135 "h" @83
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); while (c) { look(x) }; takeh(h) }",
            Some(("LOAN_CONFLICT", 83)),
        ),
        // l3: L0135 "h" @88 (List<Int>)
        (
            "fun f(own h: H, l: List<Int>) { borrow val x = view(h); for (n in l) { look(x) }; takeh(h) }",
            Some(("LOAN_CONFLICT", 88)),
        ),
        // l4: L0135 "h" @89 (List<Int>)
        (
            "fun f(own h: H, l: List<Int>) { for (n in l) { }; borrow val x = view(h); look(x); takeh(h) }",
            Some(("LOAN_CONFLICT", 89)),
        ),
        // lp2: L0135 "h" @85
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); loop { look(x); break }; takeh(h) }",
            Some(("LOAN_CONFLICT", 85)),
        ),
        // lp3: L0135 "h" @81
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); while (c) { look(x); takeh(h) } }",
            Some(("LOAN_CONFLICT", 81)),
        ),
        // Guide v0.94 R-loop（SPEC-1021）：循环体内的借用局部每轮建立、本轮结束，循环后来源可交付；
        // 包括嵌套在 `if` 中。
        (
            "fun f(own h: H, c: Boolean) { while (c) { borrow val x = view(h); look(x) }; takeh(h) }",
            None,
        ),
        (
            "fun f(own h: H, c: Boolean) { while (c) { if (c) { borrow val x = view(h); look(x) } }; takeh(h) }",
            None,
        ),
        // ex: L0135 "h" @85
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); val b = c && c; takeh(h) }",
            Some(("LOAN_CONFLICT", 85)),
        ),
        // r2: L0135 "h" @69
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); takeh(h); return }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        // qc: L0135 "h" @62
        (
            "fun f(own h: H) { borrow val x = view(h); val n = x.id; takeh(h); look(x) }",
            Some(("LOAN_CONFLICT", 62)),
        ),
        // qd: L0135 "h" @75
        (
            "fun f(own h: H) { borrow val x = view(h); borrow val y = x; look(x); takeh(h); look(y) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        // qe: L0135 "h" @69
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); if (c) { takeh(h); return }; look(x) }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        // q1: L0135 "h" @47
        (
            "fun f(own h: H) { borrow val n = h.r.id; takeh(h); val m = n }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        // q2
        (
            "fun f(own h: H) { val k = h; borrow val x = k; lookh(x); takeh(k) }",
            None,
        ),
        // q4
        (
            "fun f(own h: H) { borrow val x = view(h); lookh(h); look(x); takeh(h) }",
            None,
        ),
        // q5: L0135 "h" @50
        (
            "fun f(own h: H) { borrow val x = view(h); both(x, h) }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        // q6
        (
            "fun f(own h: H) { borrow val x = view(h); val s = \"${x.id}\"; takeh(h) }",
            None,
        ),
        // q9: L0131 "h" @48
        (
            "fun f(own h: H) { takeh(h); borrow val x = view(h) }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        // qa: L0131 "r" @45
        (
            "fun f(own h: H) { takeh(h); borrow val x = h.r }",
            Some(("LOAN_UNAVAILABLE", 45)),
        ),
        // qf
        (
            "fun f(own h: H) { var k = H(R(1)); borrow val x = view(k); look(x); k = h }",
            None,
        ),
        // qh
        (
            "fun f(own h: H) { borrow val x = view(h); takeh(h); val z = 1 }",
            None,
        ),
        // ps
        (
            "fun f(h: H, own g: H) { borrow val x = view(h); takeh(g); look(x) }",
            None,
        ),
        // as1
        (
            "fun f(own h: H) { var k = H(R(1)); borrow val x = view(k); look(x); k = H(R(2)); takeh(k) }",
            None,
        ),
        // 白名单的排除项：`?.`、`||`、`if` 表达式使整块非直线（前端 L0135）；
        // 一元负号与字符串插值仍是直线（前端接受）。
        (
            "fun f(own h: H, n: String?) { borrow val x = view(h); look(x); n?.length; takeh(h) }",
            Some(("LOAN_CONFLICT", 80)),
        ),
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); val k = c || c; takeh(h) }",
            Some(("LOAN_CONFLICT", 85)),
        ),
        (
            "fun f(own h: H, c: Boolean) { borrow val x = view(h); look(x); val k = if (c) 1 else 2; takeh(h) }",
            Some(("LOAN_CONFLICT", 94)),
        ),
        (
            "fun f(own h: H) { borrow val x = view(h); look(x); val k = -x.id; val s = \"${k}\"; takeh(h) }",
            None,
        ),
        // 语料 overlap_owned_after_borrow：同一调用先借出来源再交付它；前端只报冲突（L0135，
        // 第二个 `h`），不报借用结果的来源不可用。
        (
            "fun f(own h: H) { borrow val x = vw2(h, h); look(x) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn borrow_locals_consume_and_inout_are_rejected_by_kernel() {
    // SPEC-1037：消费移动专属借用局部（L0133 -> MOVE_BORROWED）与带显式 `&` 独占借用借用局部/
    // `for` 元素（L0134 -> LOAN_IMMUTABLE），同时保持早先的来源不可用（L0131）与来源冲突（L0135）优先。
    let lib = "fun bump(inout r: R) {}\nfun bumph(inout h: H) {}\nfun bumpi(inout n: Int) {}\n\
        fun pair(r: R, inout s: R) {}\nfun pair_own(r: R, own s: R) {}\n";
    for (function, expected) in [
        // L0133: 传给 own 形参、初始化 val、赋值、return。
        (
            "fun f(own h: H) { borrow val x = h; takeh(x) }",
            Some(("MOVE_BORROWED", 42)),
        ),
        (
            "fun f(own h: H) { borrow val x = view(h); take(x) }",
            Some(("MOVE_BORROWED", 47)),
        ),
        (
            "fun f(own h: H) { borrow val x = h.r; val y = x }",
            Some(("MOVE_BORROWED", 46)),
        ),
        (
            "fun f(own h: H) { var y = R(1); borrow val x = view(h); y = x }",
            Some(("MOVE_BORROWED", 60)),
        ),
        (
            "fun f(own h: H): R { borrow val x = view(h); return x }",
            Some(("MOVE_BORROWED", 52)),
        ),
        // 优先级：来源已移出先报 L0131，来源在借用期间被移出先报 L0135。
        (
            "fun f(own h: H) { takeh(h); borrow val x = view(h); take(x) }",
            Some(("LOAN_UNAVAILABLE", 48)),
        ),
        (
            "fun f(own h: H) { borrow val x = view(h); takeh(h); take(x) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        // L0134: 带显式 `&` 独占借用借用局部（来源为 view、字段、根、Copyable）或 `for` 元素。
        (
            "fun f(own h: H) { borrow val x = view(h); bump(&x) }",
            Some(("LOAN_IMMUTABLE", 47)),
        ),
        (
            "fun f(own h: H) { borrow val x = h; bumph(&x) }",
            Some(("LOAN_IMMUTABLE", 42)),
        ),
        (
            "fun f(own h: H) { borrow val x = h.r; pair(x, &x) }",
            Some(("LOAN_IMMUTABLE", 46)),
        ),
        (
            "fun f(own h: H) { borrow val x = view(h); takeh(h); bump(&x) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        (
            "fun f(own h: H) { borrow val n = h.r.id; bumpi(&n) }",
            Some(("LOAN_IMMUTABLE", 47)),
        ),
        (
            "fun f(xs: List<R>) { for (r in xs) { bump(&r) } }",
            Some(("LOAN_IMMUTABLE", 42)),
        ),
        (
            "fun f(own h: H) { borrow val x = view(h); pair_own(x, x) }",
            Some(("MOVE_BORROWED", 54)),
        ),
    ] {
        assert_eq!(judged(&format!("{lib}{function}")), expected, "{function}");
    }
}

#[test]
fn borrow_locals_the_kernel_cannot_check_stay_out_of_scope() {
    for function in [
        // `as` 在完整流水线报 L0165（类型延后），所有权语义未定义。
        "fun f(own h: H) { borrow val x = view(h); look(x); (x as R).id; takeh(h) }",
        // L0162：需要可空转换。
        "fun f(own h: H) { borrow val x: R? = view(h); takeh(h) }",
        // L0164：lambda 捕获借用局部（前端不支持的捕获，否则会被内核静默接受）。
        "fun run(g: () -> Int): Int = g()\nfun f(own h: H) { borrow val x = view(h); val k = run { x.id } }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}

#[test]
fn borrow_locals_inside_a_lambda_body_are_judged_by_its_own_input() {
    // 闭包捕获 L3：lambda 体单独投影，体内的局部所有权由体的输入判定（前端 L0135、L0131）。此前
    // 体内出现移动专属值即报告范围外（复审发现的缺口：否则体内错误被整体跳过）。
    let lib = "fun run(g: () -> Int): Int = g()\nfun mk(): H = H(R(1))\n";
    for (function, expected) in [
        (
            "fun f(own h: H) { val k = run { val g = mk(); borrow val x = g.r; takeh(g); look(x); 1 }; takeh(h) }",
            Some(("LOAN_CONFLICT", 72)),
        ),
        (
            "fun f(own h: H) { val k = run { val g = mk(); takeh(g); takeh(g); 1 }; takeh(h) }",
            Some(("MOVE_UNAVAILABLE", 62)),
        ),
    ] {
        assert_eq!(judged(&format!("{lib}{function}")), expected, "{function}");
    }
}

#[test]
fn copyable_elvis_keeps_the_block_conservative() {
    // 已知差异：前端在三个表达式都可复制且正常结束时把 `?:` 算作直线并接受此例；宿主白名单
    // 不含 `?:`，借用持有到作用域退出，内核更严（对照中表现为 kernel_only_reject，可见）。
    assert_eq!(
        judged(
            "fun f(own h: H, n: Int?) { borrow val x = view(h); look(x); val k = n ?: 1; takeh(h) }"
        ),
        Some(("LOAN_CONFLICT", 82))
    );
}

#[test]
fn borrow_locals_of_borrowed_parameters_are_shared_loans() {
    // 前端接受：Borrow 形参是 Shared 根（K2 起跟踪），以它为根的借用局部是对它的共享借用。
    let source = format!("{PRE}fun f(h: H) {{ borrow val x = view(h); look(x) }}\n");
    let projection = project(&source, "f").expect("在范围内");
    assert_eq!(projection.tracked, 1);
    assert_eq!(projection.check(), Ok(()));
}

#[test]
fn a_borrow_local_of_a_move_only_element_is_an_element_move() {
    // SPEC-1008：初值是移动专属元素的下标时，前端按普通 `val` 处理：尝试移出元素（L0136 在下标表达式，
    // 借用形参亦然），根不可用时先报 L0131 在根名；此后的名称是拥有值。
    for (function, expected) in [
        (
            "fun f() { var xs = mutableListOf(R(1)); borrow val l = xs[0]; take(l); look(l) }",
            Some(("MOVE_ELEMENT", 55)),
        ),
        (
            "fun f() { var xs = mutableListOf(R(1)); takel(xs); borrow val l = xs[0] }",
            Some(("MOVE_UNAVAILABLE", 66)),
        ),
        (
            "fun f(xs: MutableList<R>) { borrow val l = xs[0]; look(l) }",
            Some(("MOVE_ELEMENT", 43)),
        ),
        (
            "fun f(c: Boolean) { val xs = mutableListOf(R(1)); borrow val l = xs[if (c) 0 else 1]; look(l) }",
            Some(("MOVE_ELEMENT", 65)),
        ),
        (
            "fun f() { val xs = mutableListOf(R(1)); val y = R(2); take(y); borrow val l = xs[0]; look(y) }",
            Some(("MOVE_ELEMENT", 78)),
        ),
        // SPEC-1036：Guide v0.94 R-loop 起循环体内以移动专属元素下标为初值的 `borrow val` 同样
        // 报 L0136（根不可用时报 L0131），不再报 L0164。
        (
            "fun f(c: Boolean) { val xs = mutableListOf(R(1)); while (c) { borrow val l = xs[0]; look(l) } }",
            Some(("MOVE_ELEMENT", 77)),
        ),
        (
            "fun f(c: Boolean) { val xs = mutableListOf(R(1)); takel(xs); while (c) { borrow val l = xs[0] } }",
            Some(("MOVE_UNAVAILABLE", 88)),
        ),
        (
            "fun f() { val xs = mutableListOf(R(1)); loop { borrow val l = xs[0]; break } }",
            Some(("MOVE_ELEMENT", 62)),
        ),
        (
            "fun f(ys: List<Int>) { val xs = mutableListOf(R(1)); for (y in ys) { borrow val l = xs[0] } }",
            Some(("MOVE_ELEMENT", 84)),
        ),
        (
            "fun f(c: Boolean) { val xs = mutableListOf(R(1)); while (c) { if (c) { borrow val l = xs[0] } } }",
            Some(("MOVE_ELEMENT", 86)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
    // Copyable 元素与元素的字段链（含循环体内）：前端报 L0162（需要稳定来源），仍为范围外。
    for (function, reason) in [
        (
            "fun f() { val ns = mutableListOf(1); borrow val l = ns[0] }",
            "general: borrow local initializer",
        ),
        (
            "fun f() { val hs = mutableListOf(H(R(1))); borrow val l = hs[0].r; look(l) }",
            "general: borrow local initializer",
        ),
        (
            "fun f(c: Boolean) { val ns = mutableListOf(1); while (c) { borrow val l = ns[0] } }",
            "general: borrow local initializer",
        ),
        (
            "fun f(c: Boolean) { val hs = mutableListOf(H(R(1))); while (c) { borrow val l = hs[0].r; look(l) } }",
            "general: borrow local initializer",
        ),
    ] {
        let source = format!("{PRE}{function}\n");
        assert_eq!(
            project(&source, "f").err().as_deref(),
            Some(reason),
            "{function}"
        );
    }
}
