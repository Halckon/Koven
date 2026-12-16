//! 通用投影：循环中的报告次序（SPEC-0978）。前端只用循环前的状态检查一次循环体；循环体没有错误时，
//! 循环体中移出、在循环头仍活跃的值报在移出处（“may be used again on the next loop iteration”）。
//! 内核先按忽略回边的首轮状态检查，没有拒绝时才把回边造成的不可用报在循环体内的移出处。期望值与
//! `kovenc check` 的前端诊断逐例对照（前端两种情形都是 L0131）；码沿用内核中被拒绝的那次使用（`look`
//! 借用为 LOAN_UNAVAILABLE，`take` 移出为 MOVE_UNAVAILABLE）。偏移从 `fun f` 起算，None 为双方接受。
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
fun take(own r: R) {}\n\
fun look(r: R): Boolean = true\n\
fun poke(inout r: R): Boolean = true\n";

/// 首个拒绝的码与相对 `fun f` 的偏移；范围外时 panic。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn a_value_moved_in_a_loop_body_is_reported_where_it_moves() {
    for (function, expected) in [
        // 首轮无错：回边上的再次使用报在移出处 `take(y)`，不是更早的 `look(y)`。
        (
            "fun f(c: Boolean) { val y = R(1); while (c) { look(y); take(y) } }",
            Some(("LOAN_UNAVAILABLE", 60)),
        ),
        // 两个值：前端各报一次移出处；内核取区间最前者。
        (
            "fun f(c: Boolean) { val y = R(1); val z = R(2); while (c) { look(z); look(y); take(z); take(y) } }",
            Some(("LOAN_UNAVAILABLE", 83)),
        ),
        // 内层循环里的读取：仍报在外层循环体内的移出处。
        (
            "fun f(c: Boolean) { val y = R(1); while (c) { while (c) { look(y) }; take(y) } }",
            Some(("LOAN_UNAVAILABLE", 74)),
        ),
        // 分支内移出，同样报在移出处。
        (
            "fun f(c: Boolean) { val y = R(1); while (c) { if (c) { take(y) } } }",
            Some(("MOVE_UNAVAILABLE", 60)),
        ),
        // 循环后的使用：前端先报回边（移出处 @51），再报循环后的使用 @62；循环之后的代码看到一轮
        // 循环体中的移出，内核在首轮即报后者（SPEC-1004）。
        (
            "fun f(c: Boolean) { val y = R(1); while (c) { take(y) }; look(y) }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
        // 只算会回到循环头的移出：跳出循环（@69 后 break）或随后重新赋值的移出不计，报在 @87、@90。
        (
            "fun f(c: Boolean) { var y = R(1); while (c) { look(y); if (c) { take(y); break }; take(y) } }",
            Some(("LOAN_UNAVAILABLE", 87)),
        ),
        (
            "fun f(c: Boolean) { var y = R(1); while (c) { look(y); if (c) { take(y); y = R(2) }; take(y) } }",
            Some(("LOAN_UNAVAILABLE", 90)),
        ),
        // 移出处只取包含被拒绝使用的循环：第一个循环里的移出（跨块重新赋值）不影响第二个循环（@113）。
        (
            "fun f(c: Boolean) { var y = R(0); while (c) { take(y); if (c) { y = R(1) } else { y = R(2) } }; while (c) { take(y) } }",
            Some(("MOVE_UNAVAILABLE", 113)),
        ),
        // 同块内移出后重新赋值，再次移出：报在第二次移出处（@79）。
        (
            "fun f(c: Boolean) { var y = R(0); while (c) { look(y); take(y); y = R(1); take(y) } }",
            Some(("LOAN_UNAVAILABLE", 79)),
        ),
        // 循环体内声明的临时值在循环头不活跃，其连带拒绝不映射；报在 `y` 的移出处（@78）。
        (
            "fun f(c: Boolean) { var y = R(0); while (c) { look(y); val t = y; y = t; take(y) } }",
            Some(("LOAN_UNAVAILABLE", 78)),
        ),
        // 每轮重新赋值、移出后跳出：双方接受。
        (
            "fun f(c: Boolean) { var y = R(1); while (c) { look(y); take(y); y = R(2) } }",
            None,
        ),
        (
            "fun f(c: Boolean) { val y = R(1); while (c) { look(y); if (c) { take(y); break } } }",
            None,
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_first_iteration_error_hides_the_back_edge() {
    // 首轮已在 `look(y)` 出错（@60）：前端不再检查回边，内核也不报更早的回边上的 `take(y)`。
    assert_eq!(
        judged("fun f(c: Boolean) { val y = R(1); while (c) { take(y); look(y) } }"),
        Some(("LOAN_UNAVAILABLE", 60))
    );
}

#[test]
fn code_after_a_loop_sees_the_moves_of_one_iteration() {
    // SPEC-1004：前端的循环出口状态是循环前状态并上循环体走一遍后的状态（next、break、continue）。
    // 循环之后的 `&r` 因此先在名称处报不可用（L0131）；首轮若对循环之后也忽略回边，根仍可用，会先报
    // 不可变（L0134 在 `&`）。循环头与循环体仍按首轮检查。
    for (function, expected) in [
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { look(r); if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 83)),
        ),
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 74)),
        ),
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { take(r) }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 63)),
        ),
        // 内层循环之后、仍在外层循环体内。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { while (c) { if (c) { take(r) } }; poke(&r) } }",
            Some(("LOAN_UNAVAILABLE", 86)),
        ),
        // 对照：`break` 分支在循环体内，按首轮检查，回边上的移出仍报在移出处。
        (
            "fun f(c: Boolean) { val r = R(1); while (c) { if (c) { look(r); break }; take(r) } }",
            Some(("MOVE_UNAVAILABLE", 78)),
        ),
        // 对照：同块内重新赋值，循环之后可用。
        (
            "fun f(c: Boolean) { var r = R(1); while (c) { take(r); r = R(2) }; poke(&r) }",
            None,
        ),
        // 对照：另一个值的不可变在先（L0134 @96）。
        (
            "fun f(c: Boolean) { val r = R(1); val s = R(2); while (c) { if (c) { take(r) }; look(s) }; poke(&s); poke(&r) }",
            Some(("LOAN_IMMUTABLE", 96)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn a_loop_statement_exits_only_through_break() {
    // SPEC-1004：`loop` 没有条件出口，前端的出口状态只有首轮的 `break` 状态，不并上一轮循环体。
    // 循环体开头的 `if (c) { break }` 不是循环头的条件出口：`break` 分支与循环之后都不见回边上的移出，
    // 移出照常报在移出处（L0131）。
    for (function, expected) in [
        (
            "fun f(c: Boolean) { var r = R(1); loop { if (c) { break }; take(r) }; look(r) }",
            Some(("MOVE_UNAVAILABLE", 64)),
        ),
        (
            "fun f(c: Boolean) { val r = R(1); loop { if (c) { break }; take(r) }; poke(&r) }",
            // 循环之后 `r` 仍可用，首轮先报不可变在 `&`（前端同样报 L0134 @75）。
            Some(("LOAN_IMMUTABLE", 75)),
        ),
        (
            "fun f(c: Boolean) { val r = R(1); loop { if (c) { look(r); break }; take(r) }; poke(&r) }",
            // `break` 分支里的 `look(r)` 按首轮可用；随后同上报不可变在 `&`（前端 L0134 @84）。
            Some(("LOAN_IMMUTABLE", 84)),
        ),
        // 对照：`break` 在移出之后，循环之后经 `break` 见到移出，报在使用处（前端在移出处与此处都报）。
        (
            "fun f(c: Boolean) { var r = R(1); loop { take(r); if (c) { break } }; look(r) }",
            Some(("LOAN_UNAVAILABLE", 75)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn code_after_a_loop_sees_moves_through_a_multi_block_condition() {
    // SPEC-1006：条件跨多块时，条件为假的出口不是循环头的直接后继。前端的出口状态仍并上一轮循环体，
    // 循环之后的 `&r` 先在名称处报不可用（L0131）；只经循环头一块时内核先报不可变在 `&`（L0134）。
    for (function, expected) in [
        (
            "fun f(c: Boolean, d: Boolean) { val r = R(1); while (c && d) { if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 91)),
        ),
        (
            "fun f(c: Boolean, d: Boolean) { val r = R(1); while (c || d) { if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 91)),
        ),
        (
            "fun f(c: Boolean, d: Boolean) { val r = R(1); while (if (c) d else false) { if (c) { take(r) } }; poke(&r) }",
            Some(("LOAN_UNAVAILABLE", 104)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}
