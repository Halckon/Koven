//! 跨语句借用 P3：借用式 `for`（Guide 12 §37）。期望值与固定前端（`analyze_basic_unit_ownership`）
//! 逐例对照，注释为前端诊断（码、主区间文本）；偏移从 `fun f` 起算，None 为双方接受。
//! L0135、L0134 分别对应内核 `LOAN_CONFLICT`、`LOAN_IMMUTABLE`，L0131 对应 `MOVE_UNAVAILABLE`/`LOAN_UNAVAILABLE`。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend_kernel::Failure;

const PRE: &str = "class R(val id: Int)\n\
class H(val r: R, val l: List<R>)\n\
value class P(val a: R, val b: R)\n\
fun takep(own l: List<P>) {}\n\
fun takeh(own h: H) {}\n\
fun take(own r: R) {}\n\
fun look(r: R) {}\n\
fun lookl(l: List<R>) {}\n\
fun takel(own l: List<R>) {}\n\
fun takei(own l: List<Int>) {}\n\
fun mkl(): List<R> = listOf(R(1))\n\
fun keep(own l: List<R>): List<R> = l\n\
fun view(h: H): borrow R from h = h.r\n\
fun viewl(h: H): borrow List<R> from h = h.l\n\
fun poke(inout r: R) {}\n";

/// 首个拒绝的码与相对 `fun f` 的偏移；范围外时 panic。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    // 每例都有被跟踪的 owned 值，判定来自内核而非“无槽即接受”。
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn the_source_loan_spans_the_whole_loop_until_it_is_left() {
    // source 借用覆盖循环体与回边：体内移动 source 即冲突，即使随后 break 或 return（s1、s5、c6、
    // 主干此前静默接受 Copyable 元素的这类写法）；正常耗尽、break 与 return 之后才结束（f1、s3、t3）。
    // temporary source 没有别名（sc、tc）；元素是本轮借用。
    for (function, expected) in [
        // c6: L0135 "l" @60
        (
            "fun f(own l: List<R>): List<R> { for (r in l) { return keep(l) }; return l }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        // f1
        (
            "fun f(own l: List<R>) { for (r in l) { look(r) }; val m = l }",
            None,
        ),
        // f2: L0135 "l" @47
        (
            "fun f(own l: List<R>) { for (r in l) { val m = l } }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        // f4: L0131 "k" @54
        (
            "fun f(own l: List<R>, own k: R) { for (r in l) { take(k) } }",
            Some(("MOVE_UNAVAILABLE", 54)),
        ),
        // s1: L0135 "l" @47
        (
            "fun f(own l: List<Int>) { for (n in l) { takei(l); break } }",
            Some(("LOAN_CONFLICT", 47)),
        ),
        // s2: L0135 "l" @60
        (
            "fun f(own l: List<Int>) { for (n in l) { if (n > 0) { takei(l) }; break } }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        // s3
        (
            "fun f(own l: List<Int>) { for (n in l) { break }; takei(l) }",
            None,
        ),
        // s4
        (
            "fun f(own l: List<Int>) { for (n in l) { continue }; takei(l) }",
            None,
        ),
        // s5: L0135 "l" @59
        (
            "fun f(own l: List<Int>): List<Int> { for (n in l) { return l }; return l }",
            Some(("LOAN_CONFLICT", 59)),
        ),
        // s6
        (
            "fun f(own l: List<R>) { for (r in l) { lookl(l); look(r) }; takel(l) }",
            None,
        ),
        // s7
        (
            "fun f(own l: List<R>) { for (r in l) { for (q in l) { look(q) } }; takel(l) }",
            None,
        ),
        // s8: L0135 "l" @60
        (
            "fun f(own l: List<R>) { for (r in l) { for (q in l) { takel(l); break } } }",
            Some(("LOAN_CONFLICT", 60)),
        ),
        // s9: L0131 "l" @44
        (
            "fun f(own l: List<R>) { takel(l); for (r in l) { look(r) } }",
            Some(("LOAN_UNAVAILABLE", 44)),
        ),
        // sa: L0135 "h" @41
        (
            "fun f(own h: H) { for (r in h.l) { takeh(h); break } }",
            Some(("LOAN_CONFLICT", 41)),
        ),
        // sb
        (
            "fun f(own h: H) { for (r in h.l) { look(r) }; takeh(h) }",
            None,
        ),
        // sc
        (
            "fun f(own k: R) { for (r in mkl()) { take(k); break } }",
            None,
        ),
        // sd
        (
            "fun f(own k: R) { for (r in mkl()) { look(r) }; take(k) }",
            None,
        ),
        // se
        (
            "fun f(l: List<R>, own k: R) { for (r in l) { look(r); take(k); return } }",
            None,
        ),
        // sg: L0135 "l" @78
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c) { continue }; takel(l); return } }",
            Some(("LOAN_CONFLICT", 78)),
        ),
        // sh
        (
            "fun f(own m: Map<Int, R>) { for ((k, v) in m) { look(v) }; val n = m }",
            None,
        ),
        // si: L0135 "m" @56
        (
            "fun f(own m: Map<Int, R>) { for ((k, v) in m) { val n = m; break } }",
            Some(("LOAN_CONFLICT", 56)),
        ),
        // sj: L0134 "l" @46
        (
            "fun f(own l: MutableList<R>) { for (r in l) { l.add(R(1)); break } }",
            Some(("LOAN_IMMUTABLE", 46)),
        ),
        // sk: L0135 "g" @50
        (
            "fun f(own l: List<R>) { var g = l; for (r in g) { g = mkl(); break } }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        // sl
        (
            "fun f(n: Int, own k: R) { for (i in 0..n) { take(k); break } }",
            None,
        ),
        // t1
        (
            "fun f(own l: List<R>) { for (r in l) { for (q in l) { break }; look(r) }; takel(l) }",
            None,
        ),
        // t2: L0135 "l" @69
        (
            "fun f(own l: List<R>) { for (r in l) { for (q in l) { break }; takel(l); break } }",
            Some(("LOAN_CONFLICT", 69)),
        ),
        // t3
        (
            "fun f(own l: List<R>): Int { for (r in l) { for (q in l) { return 1 } }; takel(l); return 0 }",
            None,
        ),
        // t4
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c) { continue }; look(r) }; takel(l) }",
            None,
        ),
        // t5
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c) { break } }; takel(l) }",
            None,
        ),
        // t6: L0135 "l" @66
        (
            "fun f(own l: List<R>, c: Boolean) { for (r in l) { if (c) { takel(l); return } } }",
            Some(("LOAN_CONFLICT", 66)),
        ),
        // t7: L0135 "h" @75
        (
            "fun f(own h: H) { borrow val x = viewl(h); for (r in x) { look(r) }; takeh(h) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        // t8
        (
            "fun f(own h: H) { borrow val x = viewl(h); for (r in x) { look(r) } }",
            None,
        ),
        // t9
        (
            "fun f(l: List<R>, own k: R) { for (r in l) { look(r) }; take(k) }",
            None,
        ),
        // tc
        (
            "fun f(own l: List<R>) { for (r in keep(l)) { look(r) } }",
            None,
        ),
        // td: L0131 "l" @51
        (
            "fun f(own l: List<R>) { for (r in keep(l)) { takel(l); break } }",
            Some(("MOVE_UNAVAILABLE", 51)),
        ),
        // tg
        (
            "fun f(own l: List<R>) { var g = l; for (r in g) { look(r) }; g = mkl(); takel(g) }",
            None,
        ),
        // th
        (
            "fun f(own l: List<R>, own k: R) { for (r in l) { if (r.id > 0) { take(k); return } }; take(k) }",
            None,
        ),
        // ti
        (
            "fun f(own l: List<R>) { val n = 1; for (r in l) { val m = n; look(r) }; takel(l) }",
            None,
        ),
        // tj
        (
            "fun f(own l: List<R>, c: Boolean) { while (c) { for (r in l) { break } }; takel(l) }",
            None,
        ),
        // u1: L0135 "l" @45。`_` 不引入名称，source 借用照常覆盖循环体。
        (
            "fun f(own l: List<R>) { for (_ in l) { takel(l); break } }",
            Some(("LOAN_CONFLICT", 45)),
        ),
        // u2
        ("fun f(own l: List<R>) { for (_ in l) { }; takel(l) }", None),
        // u3
        (
            "fun f(own l: List<P>) { for ((_, b) in l) { look(b) }; takep(l) }",
            None,
        ),
        // u4: L0135 "l" @50
        (
            "fun f(own l: List<P>) { for ((_, b) in l) { takep(l); break } }",
            Some(("LOAN_CONFLICT", 50)),
        ),
        // tm
        (
            "fun f(own l: List<R>) { for (r in (l)) { look(r) }; takel(l) }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn element_inout_is_rejected_by_the_kernel() {
    // SPEC-1037：L0134，借用元素不是可变 place，`&r` 由内核报 LOAN_IMMUTABLE。
    assert_eq!(
        judged("fun f(own l: MutableList<R>) { for (r in l) { poke(&r) } }"),
        Some(("LOAN_IMMUTABLE", 51))
    );
}

#[test]
fn element_uses_the_kernel_cannot_check_stay_out_of_scope() {
    for function in [
        // L0133：交付借用元素或 Map 分量，或用它初始化 owned 局部。
        "fun f(own l: List<R>) { for (r in l) { take(r) } }",
        "fun f(own l: List<R>) { for (r in l) { val x = r } }",
        "fun f(own m: Map<Int, R>) { for ((k, v) in m) { take(v) } }",
        // u5: L0133 "b"，`_` 旁的分量仍是借用值。
        "fun f(own l: List<P>) { for ((_, b) in l) { take(b) } }",
        // 下标、`?:` 与 `if` 表达式的 source 是已有 place，不是 temporary（前端 L0135、L0131）。
        "fun takell(own ls: List<List<R>>) {}\nfun f(own ls: List<List<R>>) { for (r in ls[0]) { takell(ls); break } }",
        "fun f(own a: List<R>?, own b: List<R>) { for (r in (a ?: b)) { takel(b); break } }",
        // `?:` 把左操作数移入隐藏 owner（前端 L0131）。
        "fun takeln(own l: List<R>?) {}\nfun f(own a: List<R>?) { for (r in (a ?: mkl())) { takeln(a); break } }",
        "fun f(own a: List<R>, c: Boolean) { for (r in (if (c) a else a)) { takel(a); break } }",
    ] {
        assert!(
            project(&format!("{PRE}{function}\n"), "f").is_err(),
            "{function}"
        );
    }
}

#[test]
fn a_move_after_a_read_in_a_loop_is_reported_where_it_moves() {
    // 首轮无错，第二轮的 source 读取失败：前端把 L0131 标在循环体内的移动处（@78），内核按前端的
    // 循环报告次序同样报在这里（SPEC-0978；此前按区间取首错报在更早的读取处 @58）。
    assert_eq!(
        judged(
            "fun f(own l: List<R>, c: Boolean) { while (c) { for (r in l) { break }; takel(l) } }"
        ),
        Some(("LOAN_UNAVAILABLE", 78))
    );
}
